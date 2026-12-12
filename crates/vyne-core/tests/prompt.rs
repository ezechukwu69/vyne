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
        ..Default::default()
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
        ..DirEntry::default()
    });
    Event::DirectoryListed {
        request,
        result: Ok(entries.collect()),
    }
}

#[test]
fn a_letter_and_a_space_narrow_to_the_headings_that_begin_with_it() {
    let mut e = asking();
    let candidates = || {
        let each = [("run", "function"), ("Ran", "struct"), ("a run", "")];
        let each = each.map(|(text, group)| Candidate {
            text: text.to_owned(),
            group: group.to_owned(),
            ..Default::default()
        });
        Candidates::Listed(each.to_vec())
    };
    ask(&mut e, A, candidates(), "");
    typed(&mut e, A, "F ");
    assert_eq!(shown(&e, A), ["run"]);
    assert_eq!(prompt(&e, A).narrowed(), 2);
    typed(&mut e, A, "ran");
    assert!(shown(&e, A).is_empty());
    // No heading begins with this one, so it is a word like any other.
    ask(&mut e, B, candidates(), "a ");
    assert_eq!(shown(&e, B), ["Ran", "a run"]);
    assert_eq!(prompt(&e, B).narrowed(), 0);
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

/// Runs the script command `ask` in A's prompt.
fn within(e: &mut Editor) -> ScriptCall {
    call_of(&press(e, A, "C-t"))
}

/// What the call was told it could choose among, and which was selected.
fn told(call: &ScriptCall) -> (Vec<String>, Option<usize>) {
    let prompt = call.prompt.as_ref().expect("it ran in a prompt");
    let answers: Vec<String> = prompt.answers().collect();
    assert_eq!(prompt.matches(), answers.len());
    (answers, prompt.selected())
}

fn choosing(call: &ScriptCall, place: usize) -> Action {
    let prompt = call.prompt.as_ref().expect("it ran in a prompt");
    Action::SelectCandidate(prompt.choice(place).expect("there is such a candidate"))
}

const ACCEPT: Action = Action::Accept { input: false };
const ACCEPT_INPUT: Action = Action::Accept { input: true };

fn editing(range: std::ops::Range<usize>, new: &str) -> ChangeSet {
    ChangeSet::replace(range, new).unwrap()
}

fn ran_a_script(effects: &[Effect]) -> bool {
    effects.iter().any(|e| matches!(e, Effect::RunScript(_)))
}

#[test]
fn only_a_command_run_in_a_prompt_is_told_of_candidates() {
    let mut e = asking();
    let call = call_of(&press(&mut e, A, "C-t"));
    assert!(call.prompt.is_none());
    done(&mut e, &call, ScriptOutcome::default());

    ask(&mut e, A, listed(&["undo", "redo", "save"]), "");
    // The keys of the prompt need no script, and so are told nothing.
    assert!(!ran_a_script(&press(&mut e, A, "C-n C-n C-p")));
    typed(&mut e, A, "do");
    press(&mut e, A, "C-n");
    let call = within(&mut e);
    assert_eq!(told(&call), (vec!["undo".into(), "redo".into()], Some(1)));
    assert_eq!(call.prompt.as_ref().unwrap().choice(2), None);
    // The other session's command is not run in a prompt.
    assert!(call_of(&press(&mut e, B, "C-t")).prompt.is_none());
    done(&mut e, &call, ScriptOutcome::default());

    typed(&mut e, A, "zz");
    assert_eq!(told(&within(&mut e)), (Vec::new(), None));
}

#[test]
fn answers_in_a_file_prompt_begin_with_the_directory() {
    let mut e = asking();
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/"));
    // While the directory is listed there is nothing to tell of.
    let call = within(&mut e);
    assert_eq!(told(&call), (Vec::new(), None));
    done(&mut e, &call, ScriptOutcome::default());
    e.handle(entries(request, &["lib.rs", "sub/"]));
    let call = within(&mut e);
    assert_eq!(
        told(&call),
        (vec!["/d/lib.rs".into(), "/d/sub/".into()], None)
    );

    // Choosing a directory goes into it, undone with what else the command did.
    let outcome = ScriptOutcome {
        changes: editing(3..3, "su"),
        actions: vec![choosing(&call, 1), ACCEPT],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, &call, outcome);
    assert_eq!(listing_of(&effects).1, "/d/sub/");
    assert!(!ran_a_script(&effects));
    assert_eq!(prompt(&e, A).input(), "/d/sub/");
    assert_eq!(prompt(&e, A).cursor(), 7);
    press(&mut e, A, "C-/");
    assert_eq!(prompt(&e, A).input(), "/d/");
}

#[test]
fn a_listing_that_arrives_meanwhile_is_what_accepting_goes_by() {
    let mut e = asking();
    for (action, answer) in [(ACCEPT, "/d/new.rs"), (ACCEPT_INPUT, "/d/new")] {
        let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/new"));
        let call = within(&mut e);
        assert_eq!(told(&call), (Vec::new(), None));
        e.handle(entries(request, &["new.rs"]));
        let answered = call_of(&done(&mut e, &call, acting([action])));
        assert_eq!(answered.answer.as_deref(), Some(answer));
        done(&mut e, &answered, ScriptOutcome::default());
    }
}

#[test]
fn a_command_is_told_of_the_candidates_of_the_input_as_it_is() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo", "save"]), "");
    let first = within(&mut e);
    // Typed while it runs, and followed by another command: both come out of the
    // queue in the one event that ends the first.
    assert!(press(&mut e, A, "s a C-t").is_empty());
    let second = call_of(&done(&mut e, &first, ScriptOutcome::default()));
    assert_eq!(second.snapshot.text.to_string(), "sa");
    assert_eq!(told(&second), (vec!["save".into()], Some(0)));

    // A command run next in a prompt just asked for is told of its candidates.
    let call = call_of(&press(&mut e, B, "C-t"));
    let actions = [Action::Run("ask".to_owned()), request(listed(&["x"]), "")];
    let next = call_of(&done(&mut e, &call, acting(actions)));
    assert_eq!(told(&next), (vec!["x".into()], Some(0)));
}

#[test]
fn a_command_chooses_a_candidate_it_saw_and_accepts_it() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo", "save"]), "");
    let call = within(&mut e);
    let effects = done(&mut e, &call, acting([choosing(&call, 2)]));
    assert!(effects.is_empty(), "{effects:?}");
    assert_eq!(prompt(&e, A).selected(), Some(2));
    // Of two choices the last counts, and it need not be accepted at once.
    let call = within(&mut e);
    let actions = [choosing(&call, 0), choosing(&call, 1)];
    done(&mut e, &call, acting(actions));
    assert_eq!(prompt(&e, A).selected(), Some(1));
    // Asked first, the answer still comes after the choice.
    let call = within(&mut e);
    let actions = [ACCEPT, choosing(&call, 2)];
    let answered = call_of(&done(&mut e, &call, acting(actions)));
    assert!(closed(&e, A));
    assert_eq!(answered.command, "got");
    assert_eq!(answered.answer.as_deref(), Some("save"));
    assert!(answered.prompt.is_none());
}

#[test]
fn the_candidate_chosen_is_selected_wherever_the_edits_put_it() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo", "save"]), "");
    let call = within(&mut e);
    // "redo" goes from second to first.
    let outcome = ScriptOutcome {
        changes: editing(0..0, "re"),
        actions: vec![choosing(&call, 1), ACCEPT],
        ..ScriptOutcome::default()
    };
    let answered = call_of(&done(&mut e, &call, outcome));
    assert_eq!(answered.answer.as_deref(), Some("redo"));
    done(&mut e, &answered, ScriptOutcome::default());

    // "save" goes from third to second.
    ask(&mut e, A, listed(&["undo", "sand", "save"]), "");
    let call = within(&mut e);
    let outcome = ScriptOutcome {
        changes: editing(0..0, "sa"),
        actions: vec![choosing(&call, 2)],
        ..ScriptOutcome::default()
    };
    done(&mut e, &call, outcome);
    assert_eq!(prompt(&e, A).selected(), Some(1));
}

#[test]
fn a_candidate_that_is_no_longer_offered_is_said_to_be_and_nothing_else_is_accepted() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    let call = within(&mut e);
    let outcome = ScriptOutcome {
        changes: editing(0..0, "re"),
        actions: vec![choosing(&call, 0), ACCEPT],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, &call, outcome);
    let refusal = "undo is no longer offered, so nothing was accepted";
    assert!(said(&effects, A, refusal), "{effects:?}");
    assert!(!ran_a_script(&effects));
    assert_eq!(prompt(&e, A).input(), "re");
    assert_eq!(prompt(&e, A).selected(), Some(0));

    // The input needs no candidate selected.
    press(&mut e, A, "DEL DEL");
    let call = within(&mut e);
    let outcome = ScriptOutcome {
        changes: editing(0..0, "redo"),
        actions: vec![choosing(&call, 0), ACCEPT_INPUT],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, &call, outcome);
    assert!(
        said(&effects, A, "undo is no longer offered"),
        "{effects:?}"
    );
    assert_eq!(call_of(&effects).answer.as_deref(), Some("redo"));

    // A file of the same name in another directory is another file.
    let mut e = asking();
    let (request, _) = listing_of(&ask(&mut e, A, Candidates::Files, "/d/"));
    e.handle(entries(request, &["same"]));
    let call = within(&mut e);
    let outcome = ScriptOutcome {
        changes: editing(1..2, "e"),
        actions: vec![choosing(&call, 0), ACCEPT],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, &call, outcome);
    let refusal = "/d/same is no longer offered, so nothing was accepted";
    assert!(said(&effects, A, refusal), "{effects:?}");
    assert_eq!(listing_of(&effects).1, "/e/");
    assert_eq!(prompt(&e, A).input(), "/e/");
}

#[test]
fn accepting_for_a_command_goes_by_the_input_it_leaves() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    // Selected before, but the edit selects the first of what then matches.
    press(&mut e, A, "C-n");
    let call = within(&mut e);
    let outcome = ScriptOutcome {
        changes: editing(0..0, "un"),
        actions: vec![ACCEPT],
        ..ScriptOutcome::default()
    };
    let answered = call_of(&done(&mut e, &call, outcome));
    assert_eq!(answered.answer.as_deref(), Some("undo"));
    done(&mut e, &answered, ScriptOutcome::default());

    // Untouched, the selection is the one the user made.
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    press(&mut e, A, "C-n");
    let call = within(&mut e);
    let answered = call_of(&done(&mut e, &call, acting([ACCEPT])));
    assert_eq!(answered.answer.as_deref(), Some("redo"));
    done(&mut e, &answered, ScriptOutcome::default());

    // The refusals are the keys'.
    ask(&mut e, A, listed(&["undo"]), "");
    for action in [ACCEPT, ACCEPT_INPUT] {
        let call = within(&mut e);
        let outcome = ScriptOutcome {
            changes: editing(0..0, "z"),
            actions: vec![action],
            ..ScriptOutcome::default()
        };
        let effects = done(&mut e, &call, outcome);
        assert!(said(&effects, A, "No match"), "{effects:?}");
        assert!(!ran_a_script(&effects));
        assert!(!closed(&e, A));
    }
    // Of the two ways the last asked counts: the input is no candidate.
    press(&mut e, A, "C-a C-d C-d");
    typed(&mut e, A, "un");
    let call = within(&mut e);
    let effects = done(&mut e, &call, acting([ACCEPT, ACCEPT_INPUT]));
    assert!(said(&effects, A, "No match"), "{effects:?}");
    let call = within(&mut e);
    let answered = call_of(&done(&mut e, &call, acting([ACCEPT_INPUT, ACCEPT])));
    assert_eq!(answered.answer.as_deref(), Some("undo"));
}

#[test]
fn a_prompt_is_answered_after_all_else_the_command_did_to_it() {
    let mut e = asking();
    typed(&mut e, A, "text");
    ask(&mut e, A, Candidates::Text, "");
    typed(&mut e, A, "gone");
    let call = within(&mut e);
    let outcome = ScriptOutcome {
        messages: vec!["answering".to_owned()],
        // The new question is asked while this prompt is open.
        actions: vec![
            ACCEPT,
            Action::Save,
            Action::Undo,
            request(listed(&["other"]), ""),
        ],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, &call, outcome);
    let heard: Vec<String> = messages(&effects)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(
        heard,
        [
            "answering",
            " *minibuffer* has no file to save to",
            "There is already a prompt",
        ]
    );
    let answered = call_of(&effects);
    assert_eq!(answered.answer.as_deref(), Some(""));
    assert_eq!(answered.snapshot.text.to_string(), "text");
    assert!(closed(&e, A));
}

#[test]
fn a_command_to_run_next_runs_after_the_command_given_the_answer() {
    let mut e = asking();
    typed(&mut e, A, "ab");
    ask(&mut e, A, listed(&["undo"]), "");
    e.keymap_mut().bind("C-u", "universal-argument").unwrap();
    press(&mut e, A, "C-u");
    let call = within(&mut e);
    // Typed while the command runs.
    assert!(press(&mut e, A, "z").is_empty());
    let next = Action::Run("ask".to_owned());
    let effects = done(&mut e, &call, acting([next, ACCEPT]));
    let answered = call_of(&effects);
    assert_eq!(answered.command, "got");
    // The command to run next waits for it, and what was typed for that.
    assert_eq!(text(&e, A), "ab");
    let outcome = ScriptOutcome {
        messages: vec!["answered".to_owned()],
        ..ScriptOutcome::default()
    };
    let effects = done(&mut e, &answered, outcome);
    let next = call_of(&effects);
    assert_eq!(next.command, "ask");
    assert_eq!(next.argument.map(Argument::value), Some(4));
    assert_eq!(next.snapshot.text.to_string(), "ab");
    // What was just said is still to be seen.
    assert_eq!(e.session(A).unwrap().echo(), Some("answered"));
    done(&mut e, &next, ScriptOutcome::default());
    assert_eq!(text(&e, A), "abz");

    // With nothing to wait for, as when nothing matches, it runs at once, in the
    // prompt still open.
    ask(&mut e, A, listed(&[]), "");
    let call = within(&mut e);
    let next = Action::Run("ask".to_owned());
    let next = call_of(&done(&mut e, &call, acting([next, ACCEPT])));
    assert_eq!(told(&next), (Vec::new(), None));
}

#[test]
fn quitting_the_answered_command_drops_the_one_to_run_next() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo"]), "");
    let call = within(&mut e);
    let next = Action::Run("ask".to_owned());
    let answered = call_of(&done(&mut e, &call, acting([ACCEPT, next])));
    let effects = press(&mut e, A, "C-g");
    assert!(!ran_a_script(&effects));
    assert!(done(&mut e, &answered, ScriptOutcome::default()).is_empty());
    assert_eq!(e.session(A).unwrap().waiting(), 0);
}

#[test]
fn a_command_that_ran_in_no_prompt_cannot_answer_one() {
    let mut e = asking();
    ask(&mut e, B, listed(&["undo"]), "");
    // A prompt's choice, from a command that ran in another.
    let theirs = call_of(&press(&mut e, B, "C-t"));
    let choice = choosing(&theirs, 0);
    for action in [choice, ACCEPT, ACCEPT_INPUT] {
        let call = call_of(&press(&mut e, A, "C-t"));
        // Not even one the same outcome asks for.
        let actions = [action, request(listed(&["undo"]), "")];
        let effects = done(&mut e, &call, acting(actions));
        assert!(said(&effects, A, "ask: there is no prompt"), "{effects:?}");
        assert!(!ran_a_script(&effects));
        assert_eq!(shown(&e, A), ["undo"]);
        press(&mut e, A, "C-g");
    }
    assert_eq!(shown(&e, B), ["undo"]);
}

#[test]
fn an_answer_that_comes_after_quitting_touches_no_prompt() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    let late = within(&mut e);
    let actions = || acting([choosing(&late, 1), ACCEPT]);
    press(&mut e, A, "C-g");
    // The prompt is as it was.
    assert!(done(&mut e, &late, actions()).is_empty());
    assert_eq!(prompt(&e, A).selected(), Some(0));
    // Nor does it reach the one that has taken its place.
    press(&mut e, A, "C-g");
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    assert!(done(&mut e, &late, actions()).is_empty());
    assert_eq!(prompt(&e, A).selected(), Some(0));
    // Nor one open while another command runs.
    let call = within(&mut e);
    assert!(done(&mut e, &late, actions()).is_empty());
    assert_eq!(e.session(A).unwrap().running_command(), Some("ask"));
    done(&mut e, &call, ScriptOutcome::default());

    let late = within(&mut e);
    e.handle(Event::SessionEnded { session: A });
    assert!(done(&mut e, &late, acting([ACCEPT])).is_empty());
}

#[test]
fn a_command_answers_only_its_own_sessions_prompt() {
    let mut e = asking();
    ask(&mut e, A, listed(&["undo", "redo"]), "");
    ask(&mut e, B, listed(&["undo", "redo"]), "");
    let call = within(&mut e);
    typed(&mut e, B, "re");
    let answered = call_of(&done(&mut e, &call, acting([choosing(&call, 1), ACCEPT])));
    assert_eq!(
        (answered.session, answered.answer.as_deref()),
        (A, Some("redo"))
    );
    assert_eq!(prompt(&e, B).input(), "re");
    assert_eq!(prompt(&e, B).selected(), Some(0));
}

#[test]
fn a_command_is_told_of_no_more_candidates_than_a_prompt_keeps() {
    let mut e = asking();
    let many: Vec<String> = (0..=CANDIDATES).map(|n| format!("c{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    ask(&mut e, A, listed(&many), "");
    let call = within(&mut e);
    let prompt = call.prompt.as_ref().unwrap();
    assert_eq!(prompt.matches(), CANDIDATES);
    assert!(prompt.choice(CANDIDATES).is_none());
    let actions = [choosing(&call, CANDIDATES - 1), ACCEPT];
    let answered = call_of(&done(&mut e, &call, acting(actions)));
    assert_eq!(answered.answer, Some(format!("c{}", CANDIDATES - 1)));
}

#[test]
fn only_scripts_are_told_the_commands_offered() {
    let mut e = asking();
    let call = call_of(&press(&mut e, A, "C-t"));
    let names: Vec<&str> = call
        .commands
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    assert!(names.contains(&"ask") && names.contains(&"undo"));
    assert!(!names.contains(&"self-insert-command"));
    let undo = call.commands.iter().find(|c| c.name == "undo").unwrap();
    assert_eq!(undo.category, "test");
    assert_eq!(undo.keys, ["C-/", "C-_", "C-x u"]);
}

/// Enters text whole in A's session, as pasting does.
fn paste(e: &mut Editor, text: &str) {
    e.handle(Event::Text {
        session: A,
        text: text.to_owned(),
    });
}

/// An editor that knows where home is, with a file prompt that begins in `initial`.
fn finding(home: &str, initial: &str) -> Editor {
    let mut e = asking();
    e.set_home(std::path::Path::new(home));
    ask(&mut e, A, Candidates::Files, initial);
    e
}

#[test]
fn a_tilde_in_a_file_prompt_replaces_the_input_with_the_home_directory() {
    let mut e = finding("/home/me", "/srv/data/");
    typed(&mut e, A, "rep");
    // Wherever the cursor is, all that was entered goes.
    press(&mut e, A, "C-a C-f");
    let effects = press(&mut e, A, "~");
    assert_eq!(prompt(&e, A).input(), "/home/me/");
    assert_eq!(prompt(&e, A).cursor(), "/home/me/".len());
    let (listing, directory) = listing_of(&effects);
    assert_eq!(directory, "/home/me/");

    e.handle(entries(listing, &["notes", "work/"]));
    assert_eq!(shown(&e, A), ["notes", "work/"]);

    // What was there can be had back, and stays: nothing expands it again.
    press(&mut e, A, "C-/");
    assert_eq!(prompt(&e, A).input(), "/srv/data/rep");

    // Typing without a pause is undone together, and `~` is typing.
    let mut e = finding("/home/me", "/srv/");
    typed(&mut e, A, "da~");
    press(&mut e, A, "C-/");
    assert_eq!(prompt(&e, A).input(), "/srv/");
}

#[test]
fn a_slash_typed_after_the_home_directory_is_not_doubled() {
    let mut e = finding("/home/me", "/srv/");
    for key in ["~", "/", "w", "/", "x"] {
        press(&mut e, A, key);
    }
    assert_eq!(prompt(&e, A).input(), "/home/me/w/x");
    // A second tilde starts again from home.
    press(&mut e, A, "~");
    assert_eq!(prompt(&e, A).input(), "/home/me/");
}

#[test]
fn a_path_entered_whole_may_begin_at_home() {
    let mut e = finding("/home/me/", "/srv/");
    paste(&mut e, "~/work/a");
    assert_eq!(prompt(&e, A).input(), "/home/me/work/a");
    paste(&mut e, "~");
    assert_eq!(prompt(&e, A).input(), "/home/me/");
}

#[test]
fn a_whole_path_after_the_directory_offered_replaces_it() {
    let mut e = finding("/home/me", "/srv/");
    paste(&mut e, "/etc/hosts");
    assert_eq!(prompt(&e, A).input(), "/etc/hosts");
    // Within a name it goes on from there.
    paste(&mut e, "/a");
    assert_eq!(prompt(&e, A).input(), "/etc/hosts/a");
    press(&mut e, A, "/ / u s r");
    assert_eq!(prompt(&e, A).input(), "/usr");
    // The home directory takes a typed slash as its own, and not a pasted path.
    press(&mut e, A, "~ / a");
    assert_eq!(prompt(&e, A).input(), "/home/me/a");
    press(&mut e, A, "~");
    paste(&mut e, "/etc/hosts");
    assert_eq!(prompt(&e, A).input(), "/etc/hosts");
}

#[test]
fn a_tilde_within_other_text_or_given_an_argument_is_only_a_tilde() {
    // Text entered whole is not taken apart, nor is another user's home looked for.
    let mut e = finding("/home/me", "/srv/");
    paste(&mut e, "notes~");
    assert_eq!(prompt(&e, A).input(), "/srv/notes~");
    paste(&mut e, "~other/x");
    assert_eq!(prompt(&e, A).input(), "/srv/notes~~other/x");

    // With an argument a typed one is inserted as many times as asked.
    e.keymap_mut().bind("C-o", "universal-argument").unwrap();
    press(&mut e, A, "C-o ~");
    assert_eq!(prompt(&e, A).input(), "/srv/notes~~other/x~~~~");
}

#[test]
fn only_file_prompts_know_what_a_tilde_stands_for() {
    let mut e = asking();
    e.set_home(std::path::Path::new("/home/me"));
    typed(&mut e, A, "~/");
    assert_eq!(text(&e, A), "~/");

    for candidates in [Candidates::Text, listed(&["~", "b"])] {
        ask(&mut e, A, candidates, "a");
        press(&mut e, A, "~ /");
        assert_eq!(prompt(&e, A).input(), "a~/");
        press(&mut e, A, "C-g");
    }
}

#[test]
fn without_a_home_directory_a_tilde_stays_as_typed() {
    let mut e = asking();
    // A relative path would depend on where the server runs.
    e.set_home(std::path::Path::new("me"));
    ask(&mut e, A, Candidates::Files, "/srv/");
    press(&mut e, A, "~ /");
    assert_eq!(prompt(&e, A).input(), "/srv/~/");
}

#[test]
fn a_home_directory_that_is_the_root_has_one_slash() {
    let mut e = finding("/", "/srv/");
    press(&mut e, A, "~ / e");
    assert_eq!(prompt(&e, A).input(), "/e");
}

#[test]
fn what_can_follow_a_prefix_is_told() {
    let mut e = asking();
    let told = |e: &Editor| -> Vec<(String, Option<String>)> {
        let found = e.continuations(A).into_iter();
        found
            .map(|(key, command)| (key.to_string(), command.map(str::to_owned)))
            .collect()
    };
    assert!(told(&e).is_empty());
    e.keymap_mut().bind("C-x 8 a", "undo").unwrap();
    press(&mut e, A, "C-x");
    let follows = told(&e);
    let of = |key: &str| follows.iter().find(|(k, _)| k == key).map(|(_, c)| c);
    assert_eq!(of("C-s"), Some(&Some("save-buffer".to_owned())));
    // More keys are wanted after this one.
    assert_eq!(of("8"), Some(&None));
    assert_eq!(of("C-f"), None);
    // Letters come before digits, and those before punctuation; letters with Meta
    // follow the other letters.
    for keys in ["C-x (", "C-x b", "C-x C-z", "C-x M-a"] {
        e.keymap_mut().bind(keys, "undo").unwrap();
    }
    let keys: Vec<String> = told(&e).into_iter().map(|(key, _)| key).collect();
    let at = |key: &str| keys.iter().position(|k| k == key).expect(key);
    assert!(at("b") < at("C-s") && at("C-s") < at("C-z"), "{keys:?}");
    assert!(at("C-z") < at("M-a") && at("M-a") < at("8"), "{keys:?}");
    assert!(at("8") < at("("), "{keys:?}");
    // A prefix given a name is told it.
    e.keymap_mut().bind("C-x 8", "+symbols").unwrap();
    assert!(told(&e).contains(&("8".to_owned(), Some("+symbols".to_owned()))));
    press(&mut e, A, "8");
    assert_eq!(told(&e), [("a".to_owned(), Some("undo".to_owned()))]);
    press(&mut e, A, "a");
    assert!(told(&e).is_empty());
}

#[test]
fn every_session_is_told_a_notice_and_keeps_it_when_it_opens_its_file() {
    let mut e = asking();
    let text = "init failed".to_owned();
    let effects = e.handle(Event::Notice { text: text.clone() });
    assert!(said(&effects, A, "init failed") && said(&effects, B, "init failed"));

    let c = SessionId(3);
    let effects = e.handle(Event::SessionStarted {
        session: c,
        user: 3,
    });
    assert!(said(&effects, c, "init failed"));
    open(&mut e, c, "/d/one", "1");
    assert_eq!(e.session(c).unwrap().echo(), Some("init failed"));
    press(&mut e, c, "C-f");
    assert_eq!(e.session(c).unwrap().echo(), None);
}

#[test]
fn what_is_told_to_several_is_kept_once_in_the_messages_and_also_when_told_to_none() {
    let mut e = asking();
    let told = |e: &mut Editor, sessions, text: &str| {
        let text = text.to_owned();
        e.handle(Event::Told { sessions, text })
    };
    let effects = told(&mut e, vec![A, B], "to both");
    assert!(said(&effects, A, "to both") && said(&effects, B, "to both"));
    assert_eq!(e.session(B).unwrap().echo(), Some("to both"));
    told(&mut e, vec![], "to nobody");
    let messages = e.buffers().find(|(_, b)| b.name() == "*messages*");
    let kept = messages.unwrap().1.buffer().text().to_string();
    assert_eq!(kept.matches("to both").count(), 1, "{kept}");
    assert_eq!(kept.matches("to nobody").count(), 1, "{kept}");
}

#[test]
fn a_candidate_clicked_is_chosen_wherever_it_has_come_to() {
    let mut e = asking();
    let choose = |number, text: &str| Event::Choose {
        session: A,
        number,
        text: text.to_owned(),
    };
    // Without a prompt it does nothing.
    assert!(e.handle(choose(0, "undo")).is_empty());
    ask(&mut e, A, listed(&["undo", "redo", "save"]), "");
    // Nothing of the name: the prompt stays.
    e.handle(choose(1, "no such candidate"));
    assert_eq!(prompt(&e, A).selected(), Some(0));
    // At the place the client had it, and then at another.
    for (number, text) in [(2, "save"), (0, "redo")] {
        let call = call_of(&e.handle(choose(number, text)));
        assert!(closed(&e, A));
        assert_eq!(call.answer.as_deref(), Some(text));
        done(&mut e, &call, ScriptOutcome::default());
        ask(&mut e, A, listed(&["undo", "redo", "save"]), "");
    }
}

/// The question put to a source among the effects: its request and the input.
fn question_of(effects: &[Effect]) -> Option<(RequestId, String)> {
    let mut found = effects.iter().filter_map(|effect| match effect {
        Effect::Complete {
            request,
            source: 7,
            input,
        } => Some((*request, input.clone())),
        _ => None,
    });
    let question = found.next();
    assert!(found.next().is_none(), "{effects:?}");
    question
}

fn answered(request: RequestId, texts: &[&str]) -> Event {
    let Candidates::Listed(candidates) = listed(texts) else {
        unreachable!("listed gives a list");
    };
    Event::Completed {
        request,
        result: Ok(candidates),
    }
}

#[test]
fn a_source_is_asked_one_question_at_a_time_and_its_candidates_are_shown_as_given() {
    let mut e = asking();
    let effects = ask(&mut e, A, Candidates::Source(7), "");
    let (first, input) = question_of(&effects).unwrap();
    assert_eq!(input, "");
    assert!(prompt(&e, A).is_loading());

    // Typing does not wait, nor ask again while a question is unanswered.
    let key = Key::sequence("x").unwrap()[0];
    let effects = e.handle(Event::Key { session: A, key });
    assert_eq!(question_of(&effects), None);
    assert_eq!(prompt(&e, A).input(), "x");

    // The answer for the earlier input is shown, though none holds the input, and
    // the input as it now is gets asked about.
    let effects = e.handle(answered(first, &["undo", "redo"]));
    assert_eq!(shown(&e, A), ["undo", "redo"]);
    let (second, input) = question_of(&effects).unwrap();
    assert_eq!(input, "x");

    // What was found for another input cannot be chosen.
    let effects = press(&mut e, A, "RET");
    assert!(said(&effects, A, "Still looking for candidates"));
    assert!(!ran_a_script(&effects) && !closed(&e, A));

    // The candidate moved to stays selected as the next ones arrive.
    press(&mut e, A, "C-n");
    let effects = e.handle(answered(second, &["undo", "save", "redo"]));
    assert_eq!(question_of(&effects), None);
    assert!(!prompt(&e, A).is_loading());
    assert_eq!(prompt(&e, A).selected(), Some(2));
    // An answer nobody waits for is dropped.
    e.handle(answered(first, &["late"]));
    assert_eq!(shown(&e, A), ["undo", "save", "redo"]);

    let call = call_of(&press(&mut e, A, "RET"));
    assert_eq!(call.answer.as_deref(), Some("redo"));
}

#[test]
fn a_source_is_told_when_its_prompt_closes_and_a_failure_is_said() {
    let mut e = asking();
    let (request, _) = question_of(&ask(&mut e, A, Candidates::Source(7), "")).unwrap();
    let ended = |effects: &[Effect], pending| {
        effects.iter().any(
            |effect| matches!(effect, Effect::EndSource { source: 7, pending: p } if *p == pending),
        )
    };
    assert!(ended(&press(&mut e, A, "C-g"), Some(request)));
    assert!(e.handle(answered(request, &["late"])).is_empty());

    let (request, _) = question_of(&ask(&mut e, A, Candidates::Source(7), "")).unwrap();
    let effects = e.handle(Event::Completed {
        request,
        result: Err("no such thing".to_owned()),
    });
    assert!(said(&effects, A, "cannot find candidates: no such thing"));
    // It is not asked about the same input again.
    assert_eq!(question_of(&effects), None);
    assert!(said(&press(&mut e, A, "RET"), A, "No match"));
    assert!(ended(&press(&mut e, A, "C-g"), None));
}

#[test]
fn what_git_says_of_a_listing_is_added_when_it_comes() {
    let mut e = asking();
    e.handle(Event::Restyle {
        changes: vec![StyleChange::Setting {
            name: "git-indicators".into(),
            value: Setting::Bool(true),
        }],
    });
    let marking = |effects: &[Effect]| {
        let mut found = effects.iter().filter_map(|effect| match effect {
            Effect::MarkDirectory {
                request,
                path,
                deep,
            } => Some((*request, path.to_str().unwrap().to_owned(), *deep)),
            _ => None,
        });
        found.next().expect("Git is asked")
    };
    let notes = |e: &Editor| -> Vec<String> {
        let shown = prompt(e, A).candidates_from(0);
        shown.map(|candidate| candidate.note.clone()).collect()
    };
    let marked = |request, changed: &[(&str, &str)]| Event::DirectoryMarked {
        request,
        changed: changed
            .iter()
            .map(|&(path, state)| (path.to_owned(), state.to_owned()))
            .collect(),
    };
    let effects = ask(&mut e, A, Candidates::Files, "/d/");
    let (listing, _) = listing_of(&effects);
    let (asked, path, deep) = marking(&effects);
    assert_eq!((path.as_str(), deep), ("/d/", false));
    // The list is shown without waiting.
    e.handle(entries(listing, &["a", "b/", "c"]));
    assert!(!prompt(&e, A).is_loading());
    assert_eq!(notes(&e), ["", "", ""]);
    press(&mut e, A, "C-n");
    let selected = prompt(&e, A).selected();
    e.handle(marked(asked, &[("a", "modified"), ("b", "untracked")]));
    assert_eq!(notes(&e), ["modified", "untracked", ""]);
    assert_eq!(prompt(&e, A).selected(), selected);
    // An answer that comes first is kept for the list, and one for a directory no
    // longer listed is neither wanted nor taken.
    let typed_effects = |e: &mut Editor, text: &str| {
        e.handle(Event::Text {
            session: A,
            text: text.to_owned(),
        })
    };
    let effects = typed_effects(&mut e, "b/");
    let (listing, _) = listing_of(&effects);
    let (asked, _, _) = marking(&effects);
    e.handle(marked(asked, &[("x", "added")]));
    e.handle(entries(listing, &["x", "y"]));
    assert_eq!(notes(&e), ["added", ""]);
    let effects = typed_effects(&mut e, "/e/");
    let (stale, _, _) = marking(&effects);
    let effects = press(&mut e, A, "C-g");
    assert!(
        effects
            .iter()
            .any(|f| matches!(f, Effect::CancelRead { request } if *request == stale)),
        "{effects:?}"
    );
    assert!(e.handle(marked(stale, &[("x", "added")])).is_empty());
}
