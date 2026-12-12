//! The mark, the kill ring, words and pages: what the core holds for the commands,
//! what it tells them and what it lets them change.

mod common;

use common::*;
use vyne_core::*;

/// An editor with sessions A and B and the script command `cmd` on `C-t`.
fn scripted() -> Editor {
    let mut e = editor(&[1, 2]);
    let definitions = vec![Definition {
        name: "cmd".to_owned(),
        description: "A command of a test.".to_owned(),
        category: "test".to_owned(),
        example: "(example cx)".to_owned(),
        interactive: true,
        runs: Runs::Script,
    }];
    assert!(e.handle(Event::Define { definitions }).is_empty());
    e.keymap_mut().bind("C-t", "cmd").unwrap();
    e
}

/// The same, with A looking at a file of these contents.
fn showing(contents: &str) -> Editor {
    let mut e = scripted();
    open(&mut e, A, "/file", contents);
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

/// Presses `C-t` and leaves the command running.
fn call(e: &mut Editor, session: SessionId) -> ScriptCall {
    call_of(&press(e, session, "C-t"))
}

fn done(e: &mut Editor, call: &ScriptCall, outcome: ScriptOutcome) -> Vec<Effect> {
    e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Ok(outcome),
    })
}

/// Runs the command, which does this.
fn run(e: &mut Editor, session: SessionId, outcome: ScriptOutcome) -> Vec<Effect> {
    let call = call(e, session);
    done(e, &call, outcome)
}

/// What a command run now is told. It is a command itself, which does nothing.
fn told(e: &mut Editor, session: SessionId) -> ScriptCall {
    let call = call(e, session);
    done(e, &call, ScriptOutcome::default());
    call
}

fn cursors(at: &[usize]) -> Selection {
    let ranges = at.iter().map(|&at| SelectionRange::cursor(at)).collect();
    Selection::new(ranges, 0).unwrap()
}

/// Ranges as anchors and heads, the first of them primary.
fn ranges(ends: &[(usize, usize)]) -> Selection {
    let ranges = ends
        .iter()
        .map(|&(anchor, head)| SelectionRange::new(anchor, head))
        .collect();
    Selection::new(ranges, 0).unwrap()
}

fn marking(at: &[usize]) -> ScriptOutcome {
    ScriptOutcome {
        mark: Some(cursors(at)),
        ..ScriptOutcome::default()
    }
}

fn activating(active: bool) -> ScriptOutcome {
    ScriptOutcome {
        mark_active: Some(active),
        ..ScriptOutcome::default()
    }
}

/// Puts a cursor at each place, marks it and selects from there.
fn mark_at(e: &mut Editor, session: SessionId, at: &[usize]) {
    let outcome = ScriptOutcome {
        selection: Some(cursors(at)),
        mark: Some(cursors(at)),
        mark_active: Some(true),
        ..ScriptOutcome::default()
    };
    assert!(run(e, session, outcome).is_empty());
}

fn acting(actions: impl IntoIterator<Item = Action>) -> ScriptOutcome {
    ScriptOutcome {
        actions: actions.into_iter().collect(),
        ..ScriptOutcome::default()
    }
}

/// A prompt whose answer `cmd` receives, offering one candidate.
fn asking(initial: &str, candidate: &str) -> Action {
    let candidates = vec![Candidate {
        text: candidate.to_owned(),
        note: String::new(),
        ..Default::default()
    }];
    Action::Prompt(Box::new(PromptRequest {
        label: "Which: ".to_owned(),
        command: "cmd".to_owned(),
        initial: initial.to_owned(),
        candidates: Candidates::Listed(candidates),
    }))
}

/// That the effects say only that the command was refused.
fn assert_refused(effects: &[Effect]) {
    let [(_, ref refusal)] = messages(effects)[..] else {
        panic!("{effects:?}");
    };
    assert!(refusal.starts_with("cmd did nothing: "), "{refusal}");
    assert_eq!(effects.len(), messages(effects).len() + 1, "{effects:?}");
}

// Marks.

#[test]
fn a_command_is_told_of_no_mark_kill_or_command_before_it_at_first() {
    let mut e = scripted();
    let call = told(&mut e, A);
    assert_eq!(call.mark, None);
    assert!(!call.mark_active);
    assert!(call.kills.is_empty());
    assert_eq!(call.previous, None);
}

#[test]
fn marks_are_set_for_each_cursor_in_the_text_after_the_edits() {
    let mut e = showing("abc");
    let outcome = ScriptOutcome {
        changes: ChangeSet::insert(0, "xy"),
        ..marking(&[1, 5])
    };
    run(&mut e, A, outcome);
    assert_eq!(text(&e, A), "xyabc");
    let call = told(&mut e, A);
    assert_eq!(call.mark, Some(cursors(&[1, 5])));
    // Marking neither selects nor moves: the cursor only follows the insertion.
    assert!(!call.mark_active);
    assert_eq!(call.selection, Selection::cursor(2));
}

#[test]
fn new_marks_replace_the_old_ones_and_an_outcome_without_any_keeps_them() {
    let mut e = showing("abcdef");
    run(&mut e, A, marking(&[1, 3]));
    run(&mut e, A, marking(&[5]));
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[5])));
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[5])));
}

#[test]
fn marks_are_moved_past_what_another_author_did_meanwhile() {
    for changes in [ChangeSet::default(), ChangeSet::insert(3, "!")] {
        let mut e = showing("abc");
        open(&mut e, B, "/file", "");
        let call = call(&mut e, A);
        typed(&mut e, B, ">> ");
        let outcome = ScriptOutcome {
            changes,
            ..marking(&[1, 3])
        };
        done(&mut e, &call, outcome);
        assert_eq!(told(&mut e, A).mark, Some(cursors(&[4, 6])));
    }
}

#[test]
fn marks_move_with_later_edits_and_stay_before_text_typed_at_them() {
    let mut e = showing("abc");
    open(&mut e, B, "/file", "");
    run(&mut e, A, marking(&[0, 2]));
    press(&mut e, A, "C-f C-f");
    typed(&mut e, A, "++");
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[0, 2])));
    press(&mut e, B, "C-f");
    typed(&mut e, B, "..");
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[0, 4])));
}

#[test]
fn undo_does_not_restore_marks() {
    let mut e = showing("abc");
    run(&mut e, A, marking(&[1]));
    let outcome = ScriptOutcome {
        changes: ChangeSet::insert(3, "d"),
        ..marking(&[2])
    };
    run(&mut e, A, outcome);
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "abc");
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[2])));
}

#[test]
fn each_buffer_has_its_own_marks_which_move_while_it_is_not_shown() {
    let mut e = showing("first");
    run(&mut e, A, marking(&[2]));
    open(&mut e, A, "/other", "second");
    assert_eq!(told(&mut e, A).mark, None);
    run(&mut e, A, marking(&[5]));
    open(&mut e, B, "/file", "");
    typed(&mut e, B, "> ");
    open(&mut e, A, "/file", "");
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[4])));
    open(&mut e, A, "/other", "");
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[5])));
}

#[test]
fn each_session_has_its_own_marks() {
    let mut e = showing("abcdef");
    open(&mut e, B, "/file", "");
    mark_at(&mut e, A, &[2]);
    let call = told(&mut e, B);
    assert_eq!((call.mark, call.mark_active), (None, false));
    run(&mut e, B, marking(&[5]));
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[2])));
    e.handle(Event::SessionEnded { session: B });
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[2])));
}

/// Outcomes that do not fit the text "é", with whatever else they ask.
fn unfit() -> [ScriptOutcome; 5] {
    let asking_more = |outcome| ScriptOutcome {
        mark_active: Some(false),
        messages: vec!["done".to_owned()],
        actions: vec![
            Action::Kill {
                pieces: vec!["lost".to_owned()],
                join: Join::New,
            },
            Action::Disconnect(Leave::Asking),
        ],
        ..outcome
    };
    [
        // Past the end.
        marking(&[3]),
        // Inside the two bytes of é.
        marking(&[1]),
        // The change fits and the mark does not.
        ScriptOutcome {
            changes: ChangeSet::insert(0, "x"),
            ..marking(&[4])
        },
        // The mark fits and the selection does not.
        ScriptOutcome {
            selection: Some(Selection::cursor(1)),
            ..marking(&[0])
        },
        // The mark fits and the change does not.
        ScriptOutcome {
            changes: ChangeSet::insert(9, "x"),
            ..marking(&[0])
        },
    ]
    .map(asking_more)
}

#[test]
fn marks_that_do_not_fit_are_refused_and_the_buffer_is_left_unmarked() {
    for outcome in unfit() {
        let mut e = showing("é");
        let call = call(&mut e, A);
        assert_refused(&done(&mut e, &call, outcome.clone()));
        assert_eq!(e.session(A).unwrap().running_command(), None);
        assert_eq!((text(&e, A).as_str(), cursor(&e, A)), ("é", 0));
        let next = told(&mut e, A);
        assert_eq!(next.mark, None, "{outcome:?}");
        assert!(!next.mark_active);
        assert!(next.kills.is_empty());
        assert_eq!(next.previous, None);
        assert_eq!(next.snapshot.version, call.snapshot.version);
    }
}

#[test]
fn a_refused_outcome_leaves_the_old_marks_and_selecting_as_they_were() {
    for outcome in unfit() {
        let mut e = showing("é");
        mark_at(&mut e, A, &[2]);
        let call = call(&mut e, A);
        assert_refused(&done(&mut e, &call, outcome.clone()));
        let next = told(&mut e, A);
        assert_eq!(next.mark, Some(cursors(&[2])), "{outcome:?}");
        assert!(next.mark_active);
        assert_eq!(next.selection, Selection::cursor(2));
        assert_eq!(text(&e, A), "é");
    }
}

#[test]
fn a_command_overtaken_in_the_same_text_sets_no_mark() {
    let mut e = showing("abc");
    open(&mut e, B, "/file", "");
    let call = call(&mut e, A);
    press(&mut e, B, "C-d");
    let outcome = ScriptOutcome {
        changes: ChangeSet::replace(0..3, "ABC").unwrap(),
        mark_active: Some(true),
        ..marking(&[3])
    };
    assert_refused(&done(&mut e, &call, outcome));
    let next = told(&mut e, A);
    assert_eq!((next.mark, next.mark_active), (None, false));
    assert_eq!(text(&e, A), "bc");
}

#[test]
fn a_read_only_buffer_may_be_marked_but_a_change_to_it_sets_nothing() {
    let mut e = scripted();
    // Something for the messages buffer to hold.
    press(&mut e, A, "C-q");
    run(&mut e, A, acting([Action::Show(MESSAGES.to_owned())]));
    let refused = ScriptOutcome {
        changes: ChangeSet::insert(0, "x"),
        mark_active: Some(true),
        ..marking(&[1])
    };
    assert_refused(&run(&mut e, A, refused));
    let call = told(&mut e, A);
    assert_eq!((call.mark, call.mark_active), (None, false));
    mark_at(&mut e, A, &[1]);
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[1])));
}

// Selecting from the mark.

/// Lines of 7, 10 and 8 bytes, starting at 0, 8 and 19, and an empty one at 28.
const LINES: &str = "one two\nthree four\nfive six\n";

/// Each motion with where it takes a cursor at 10, in the middle of `three`.
const MOTIONS: [(&str, usize); 15] = [
    ("C-f", 11),
    ("<right>", 11),
    ("C-b", 9),
    ("<left>", 9),
    ("C-n", 21),
    ("<down>", 21),
    ("C-p", 2),
    ("<up>", 2),
    ("C-a", 8),
    ("C-e", 18),
    ("M-f", 13),
    ("M-b", 8),
    ("M-<", 0),
    ("M->", 28),
    ("<end>", 18),
];

#[test]
fn every_motion_selects_from_the_mark() {
    for (key, head) in MOTIONS {
        let mut e = showing(LINES);
        mark_at(&mut e, A, &[10]);
        press(&mut e, A, key);
        assert_eq!(selection(&e, A), ranges(&[(10, head)]), "{key}");
        let call = told(&mut e, A);
        assert_eq!(call.mark, Some(cursors(&[10])), "{key}");
        assert!(call.mark_active, "{key}");
    }
}

#[test]
fn further_motions_keep_the_same_end_and_may_cross_it() {
    let mut e = showing(LINES);
    mark_at(&mut e, A, &[10]);
    press(&mut e, A, "M-f M-f");
    assert_eq!(selection(&e, A), ranges(&[(10, 18)]));
    press(&mut e, A, "M-< C-f");
    assert_eq!(selection(&e, A), ranges(&[(10, 1)]));
    press(&mut e, A, "M-> C-b");
    assert_eq!(selection(&e, A), ranges(&[(10, 27)]));
}

#[test]
fn motions_leave_a_cursor_when_not_selecting() {
    for (key, head) in MOTIONS {
        let mut e = showing(LINES);
        mark_at(&mut e, A, &[10]);
        run(&mut e, A, activating(false));
        press(&mut e, A, key);
        assert_eq!(selection(&e, A), Selection::cursor(head), "{key}");
        assert_eq!(told(&mut e, A).mark, Some(cursors(&[10])));
    }
}

#[test]
fn each_of_several_cursors_selects_from_its_own_place() {
    let cases = [
        ("C-f", [(1, 2), (10, 11)]),
        ("C-b", [(1, 0), (10, 9)]),
        ("C-n", [(1, 9), (10, 21)]),
        ("C-a", [(1, 0), (10, 8)]),
        ("C-e", [(1, 7), (10, 18)]),
        ("M-f", [(1, 3), (10, 13)]),
        ("M-b", [(1, 0), (10, 8)]),
    ];
    for (key, expected) in cases {
        let mut e = showing(LINES);
        mark_at(&mut e, A, &[1, 10]);
        press(&mut e, A, key);
        assert_eq!(selection(&e, A), ranges(&expected), "{key}");
    }
}

#[test]
fn jumping_to_an_end_of_the_buffer_selects_for_the_primary_cursor_alone() {
    for (key, head) in [("M-<", 0), ("M->", 28)] {
        let mut e = showing(LINES);
        mark_at(&mut e, A, &[1, 10]);
        press(&mut e, A, key);
        assert_eq!(selection(&e, A), ranges(&[(1, head)]), "{key}");
        assert_eq!(told(&mut e, A).mark, Some(cursors(&[1, 10])));
    }
}

#[test]
fn moving_by_words_says_when_there_is_nowhere_to_go() {
    let mut e = showing(LINES);
    assert!(said(&press(&mut e, A, "M-b"), A, "Beginning of buffer"));
    press(&mut e, A, "M->");
    assert!(said(&press(&mut e, A, "M-f"), A, "End of buffer"));
    assert_eq!(cursor(&e, A), 28);
}

#[test]
fn the_command_may_end_selecting_and_a_motion_then_drops_the_selection() {
    let mut e = showing(LINES);
    mark_at(&mut e, A, &[10]);
    press(&mut e, A, "C-f");
    run(&mut e, A, activating(false));
    // Ending it leaves the selection until something moves.
    assert_eq!(selection(&e, A), ranges(&[(10, 11)]));
    press(&mut e, A, "C-f");
    assert_eq!(selection(&e, A), Selection::cursor(12));
}

#[test]
fn the_users_own_edits_end_selecting_and_keep_the_mark() {
    for key in ["x", "RET", "DEL", "C-d", "TAB"] {
        let mut e = showing(LINES);
        mark_at(&mut e, A, &[10]);
        press(&mut e, A, key);
        let call = told(&mut e, A);
        assert!(!call.mark_active, "{key}");
        assert!(call.mark.is_some(), "{key}");
    }
    let mut e = showing(LINES);
    mark_at(&mut e, A, &[10]);
    e.handle(Event::Text {
        session: A,
        text: "pasted".to_owned(),
    });
    assert!(!told(&mut e, A).mark_active);
}

#[test]
fn a_commands_change_ends_selecting_unless_it_says_otherwise() {
    for (says, active) in [(None, false), (Some(false), false), (Some(true), true)] {
        let mut e = showing(LINES);
        mark_at(&mut e, A, &[10]);
        let outcome = ScriptOutcome {
            changes: ChangeSet::insert(0, "x"),
            mark_active: says,
            ..ScriptOutcome::default()
        };
        run(&mut e, A, outcome);
        assert_eq!(told(&mut e, A).mark_active, active, "{says:?}");
    }
}

#[test]
fn a_command_that_only_moves_keeps_selecting() {
    let mut e = showing(LINES);
    mark_at(&mut e, A, &[10]);
    let outcome = ScriptOutcome {
        selection: Some(ranges(&[(10, 12)])),
        ..marking(&[3])
    };
    run(&mut e, A, outcome);
    assert!(told(&mut e, A).mark_active);
    press(&mut e, A, "C-f");
    assert_eq!(selection(&e, A), ranges(&[(10, 13)]));
}

#[test]
fn undoing_and_redoing_end_selecting() {
    for key in ["C-/", "C-M-_"] {
        let mut e = showing(LINES);
        typed(&mut e, A, "x");
        if key == "C-M-_" {
            press(&mut e, A, "C-/");
        }
        mark_at(&mut e, A, &[0]);
        press(&mut e, A, key);
        assert!(!told(&mut e, A).mark_active, "{key}");
    }
}

#[test]
fn an_undo_the_command_asks_for_comes_after_what_it_says_of_selecting() {
    let mut e = showing(LINES);
    typed(&mut e, A, "x");
    for action in [Action::Undo, Action::Redo] {
        let outcome = ScriptOutcome {
            mark_active: Some(true),
            ..acting([action])
        };
        run(&mut e, A, outcome);
        assert!(!told(&mut e, A).mark_active);
    }
}

#[test]
fn selecting_goes_on_when_nothing_changes() {
    // Deleting at the end, nothing to undo, nothing to save and a key bound to nothing.
    for (at, key) in [(28, "C-d"), (10, "C-/"), (10, "C-x C-s"), (10, "C-q")] {
        let mut e = showing(LINES);
        mark_at(&mut e, A, &[at]);
        press(&mut e, A, key);
        assert!(told(&mut e, A).mark_active, "{key}");
    }
}

#[test]
fn what_others_do_does_not_end_selecting() {
    let mut e = showing(LINES);
    open(&mut e, B, "/file", "");
    mark_at(&mut e, A, &[10]);
    typed(&mut e, B, ">> ");
    press(&mut e, B, "C-/ C-g");
    typed(&mut e, B, "> ");
    let version = buffer_of(&e, A).buffer().version();
    let origin = Origin::from(Author::Agent("helper".to_owned()));
    let buffer = e.session(A).unwrap().window().buffer;
    let transaction = Transaction::new(version, ChangeSet::insert(0, "~"), origin);
    e.handle(Event::Edit {
        buffer,
        transaction,
    });
    press(&mut e, A, "C-f");
    assert_eq!(selection(&e, A), ranges(&[(13, 14)]));
    assert!(told(&mut e, A).mark_active);
}

#[test]
fn switching_buffers_ends_selecting_even_after_coming_back() {
    let mut e = showing(LINES);
    open(&mut e, A, "/other", "text");
    open(&mut e, A, "/file", "");
    mark_at(&mut e, A, &[10]);
    run(&mut e, A, acting([Action::Show("other".to_owned())]));
    assert!(!told(&mut e, A).mark_active);
    open(&mut e, A, "/file", "");
    let call = told(&mut e, A);
    assert_eq!(call.mark, Some(cursors(&[10])));
    assert!(!call.mark_active);
}

#[test]
fn a_command_that_selects_and_switches_buffers_leaves_nothing_selecting() {
    let mut e = showing(LINES);
    open(&mut e, A, "/other", "text");
    let outcome = ScriptOutcome {
        mark_active: Some(true),
        ..acting([Action::Show("file".to_owned())])
    };
    run(&mut e, A, outcome);
    assert!(!told(&mut e, A).mark_active);
}

#[test]
fn showing_the_buffer_already_shown_keeps_selecting() {
    let mut e = showing(LINES);
    mark_at(&mut e, A, &[10]);
    run(&mut e, A, acting([Action::Show("file".to_owned())]));
    open(&mut e, A, "/file", "");
    assert!(told(&mut e, A).mark_active);
}

#[test]
fn quitting_ends_selecting_and_keeps_the_mark() {
    let mut e = showing(LINES);
    mark_at(&mut e, A, &[10]);
    press(&mut e, A, "C-f C-g");
    assert_eq!(selection(&e, A), Selection::cursor(11));
    press(&mut e, A, "C-f");
    assert_eq!(selection(&e, A), Selection::cursor(12));
    let call = told(&mut e, A);
    assert_eq!((call.mark, call.mark_active), (Some(cursors(&[10])), false));
}

// Marks in a prompt's input.

#[test]
fn a_prompts_input_has_marks_of_its_own() {
    let mut e = showing(LINES);
    run(&mut e, A, marking(&[10]));
    run(&mut e, A, acting([asking("abc", "abc")]));
    let call = call(&mut e, A);
    assert_eq!(call.name, " *minibuffer*");
    assert_eq!((call.mark.clone(), call.mark_active), (None, false));
    assert_refused(&done(&mut e, &call, marking(&[4])));
    assert_eq!(told(&mut e, A).mark, None);
    mark_at(&mut e, A, &[2]);
    press(&mut e, A, "C-b M-b");
    let call = told(&mut e, A);
    assert_eq!(call.selection, ranges(&[(2, 0)]));
    assert_eq!((call.mark, call.mark_active), (Some(cursors(&[2])), true));

    // An edit of the input moves the mark and ends selecting.
    typed(&mut e, A, ">");
    let call = told(&mut e, A);
    assert_eq!(call.snapshot.text.to_string(), ">c");
    assert!(!call.mark_active);

    // The buffer's mark is as it was, and the next prompt has none.
    press(&mut e, A, "C-g");
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[10])));
    run(&mut e, A, acting([asking("abc", "abc")]));
    assert_eq!(told(&mut e, A).mark, None);
}

#[test]
fn marks_in_a_prompt_are_given_in_the_input_after_the_edits() {
    let mut e = scripted();
    run(&mut e, A, acting([asking("ab", "ab")]));
    let outcome = ScriptOutcome {
        changes: ChangeSet::insert(2, "cd"),
        ..marking(&[4])
    };
    let effects = run(&mut e, A, outcome);
    // A prompt's changes are told to nobody.
    assert!(effects.is_empty(), "{effects:?}");
    assert_eq!(told(&mut e, A).mark, Some(cursors(&[4])));
    press(&mut e, A, "C-g");
    assert_eq!(told(&mut e, A).mark, None);
}

// The kill ring.

/// The ring as a command sees it, newest first.
fn ring(call: &ScriptCall) -> Vec<Vec<String>> {
    call.kills.iter().map(|kill| kill.to_vec()).collect()
}

fn pieces(from: &[&str]) -> Vec<String> {
    from.iter().map(|&piece| piece.to_owned()).collect()
}

fn kill(from: &[&str], join: Join) -> Action {
    Action::Kill {
        pieces: pieces(from),
        join,
    }
}

/// Runs a command that kills one piece as an entry of its own.
fn killed(e: &mut Editor, session: SessionId, piece: &str) {
    run(e, session, acting([kill(&[piece], Join::New)]));
}

#[test]
fn kills_and_copies_are_told_to_later_commands_newest_first() {
    let mut e = scripted();
    killed(&mut e, A, "one");
    run(&mut e, A, acting([Action::Copy(pieces(&["two", "2"]))]));
    assert_eq!(ring(&told(&mut e, A)), [vec!["two", "2"], vec!["one"]]);
}

#[test]
fn a_kill_goes_with_the_commands_changes() {
    let mut e = showing("gone kept");
    let outcome = ScriptOutcome {
        changes: ChangeSet::replace(0..5, "").unwrap(),
        ..acting([kill(&["gone "], Join::New)])
    };
    run(&mut e, A, outcome);
    assert_eq!(text(&e, A), "kept");
    assert_eq!(ring(&told(&mut e, A)), [["gone "]]);
}

#[test]
fn a_kill_joins_the_newest_entry_after_or_before_it() {
    let mut e = scripted();
    killed(&mut e, A, "old");
    run(&mut e, A, acting([kill(&["b", "y"], Join::New)]));
    run(&mut e, A, acting([kill(&["c", "z"], Join::After)]));
    run(&mut e, A, acting([kill(&["a", "x"], Join::Before)]));
    assert_eq!(ring(&told(&mut e, A)), [vec!["abc", "xyz"], vec!["old"]]);
    // Another number of pieces cannot join.
    run(&mut e, A, acting([kill(&["new"], Join::After)]));
    assert_eq!(
        ring(&told(&mut e, A)),
        [vec!["new"], vec!["abc", "xyz"], vec!["old"]]
    );
}

#[test]
fn a_command_is_told_whether_the_one_before_killed_or_yanked() {
    let mut e = scripted();
    killed(&mut e, A, "one");
    assert_eq!(told(&mut e, A).previous, Some(Previous::Kill));
    for back in [0, 3] {
        run(&mut e, A, acting([Action::Yanked(back)]));
        assert_eq!(told(&mut e, A).previous, Some(Previous::Yank(back)));
        assert_eq!(told(&mut e, A).previous, None);
    }
}

#[test]
fn a_copy_is_not_something_to_join() {
    let mut e = scripted();
    killed(&mut e, A, "one");
    run(&mut e, A, acting([Action::Copy(pieces(&["two"]))]));
    assert_eq!(told(&mut e, A).previous, None);
}

#[test]
fn a_command_run_next_sees_what_the_one_asking_killed() {
    let mut e = scripted();
    let next = Action::Run("cmd".to_owned());
    let effects = run(&mut e, A, acting([next, kill(&["one"], Join::New)]));
    let call = call_of(&effects);
    assert_eq!(call.previous, Some(Previous::Kill));
    assert_eq!(ring(&call), [["one"]]);
}

#[test]
fn another_command_or_an_unbound_key_ends_what_the_one_before_did() {
    // Keys for Rust commands, one that fails, typing, quitting and unbound keys.
    let keys = ["C-f", "C-b", "x", "C-g", "C-/", "C-v", "C-q", "C-x C-q"];
    for action in [kill(&["one"], Join::New), Action::Yanked(0)] {
        for key in keys {
            let mut e = scripted();
            run(&mut e, A, acting([action.clone()]));
            press(&mut e, A, key);
            assert_eq!(told(&mut e, A).previous, None, "{key}");
        }
    }
}

#[test]
fn text_entered_whole_or_a_command_asked_for_by_name_ends_it_too() {
    let inputs = [
        Event::Text {
            session: A,
            text: "pasted".to_owned(),
        },
        Event::Invoke {
            session: A,
            command: "forward-char".to_owned(),
        },
    ];
    for input in inputs {
        let mut e = scripted();
        killed(&mut e, A, "one");
        e.handle(input.clone());
        assert_eq!(told(&mut e, A).previous, None, "{input:?}");
    }
}

#[test]
fn the_start_of_a_key_sequence_and_what_clients_report_end_nothing() {
    let mut e = scripted();
    e.keymap_mut().bind("C-c C-t", "cmd").unwrap();
    killed(&mut e, A, "one");
    e.handle(Event::Viewport {
        session: A,
        rows: 3,
    });
    e.handle(Event::Scroll {
        session: A,
        window: None,
        lines: 1,
        offset: 0,
    });
    let call = call_of(&press(&mut e, A, "C-c C-t"));
    assert_eq!(call.previous, Some(Previous::Kill));
}

#[test]
fn quitting_a_prompt_ends_what_the_command_before_did() {
    for quit in [false, true] {
        let mut e = scripted();
        let outcome = acting([kill(&["one"], Join::New), asking("", "yes")]);
        run(&mut e, A, outcome);
        if quit {
            press(&mut e, A, "C-g");
        }
        let expected = (!quit).then_some(Previous::Kill);
        assert_eq!(told(&mut e, A).previous, expected, "{quit}");
    }
}

#[test]
fn the_ring_is_one_for_the_prompt_and_the_buffers() {
    let mut e = showing("text");
    killed(&mut e, A, "outside");
    run(&mut e, A, acting([asking("", "yes")]));
    assert_eq!(ring(&told(&mut e, A)), [["outside"]]);
    killed(&mut e, A, "inside");
    press(&mut e, A, "C-g");
    open(&mut e, A, "/other", "");
    assert_eq!(ring(&told(&mut e, A)), [["inside"], ["outside"]]);
}

#[test]
fn each_session_has_its_own_ring_and_command_before() {
    let mut e = scripted();
    killed(&mut e, A, "mine");
    let call = told(&mut e, B);
    assert!(call.kills.is_empty());
    assert_eq!(call.previous, None);
    killed(&mut e, B, "theirs");
    press(&mut e, B, "C-q");
    let call = told(&mut e, A);
    assert_eq!(ring(&call), [["mine"]]);
    assert_eq!(call.previous, Some(Previous::Kill));
}

#[test]
fn a_failed_command_leaves_the_ring_alone_and_ends_what_came_before() {
    let mut e = scripted();
    killed(&mut e, A, "one");
    let call = call(&mut e, A);
    e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Err("cmd: broke".to_owned()),
    });
    let next = told(&mut e, A);
    assert_eq!(ring(&next), [["one"]]);
    assert_eq!(next.previous, None);
}

#[test]
fn a_command_given_up_on_kills_nothing() {
    let mut e = scripted();
    killed(&mut e, A, "one");
    let call = call(&mut e, A);
    press(&mut e, A, "C-g");
    done(&mut e, &call, acting([kill(&["late"], Join::After)]));
    let next = told(&mut e, A);
    assert_eq!(ring(&next), [["one"]]);
    assert_eq!(next.previous, None);
}

#[test]
fn a_change_to_a_read_only_buffer_kills_and_yanks_nothing() {
    for action in [
        kill(&["lost"], Join::After),
        Action::Copy(pieces(&["lost"])),
        Action::Yanked(0),
    ] {
        let mut e = scripted();
        press(&mut e, A, "C-q");
        killed(&mut e, A, "one");
        run(&mut e, A, acting([Action::Show(MESSAGES.to_owned())]));
        let outcome = ScriptOutcome {
            changes: ChangeSet::replace(0..1, "").unwrap(),
            ..acting([action])
        };
        assert_refused(&run(&mut e, A, outcome));
        let next = told(&mut e, A);
        assert_eq!(ring(&next), [["one"]]);
        assert_eq!(next.previous, None);
    }
}

#[test]
fn text_may_be_copied_from_a_read_only_buffer() {
    let mut e = scripted();
    run(&mut e, A, acting([Action::Show(MESSAGES.to_owned())]));
    run(&mut e, A, acting([Action::Copy(pieces(&["read"]))]));
    assert_eq!(ring(&told(&mut e, A)), [["read"]]);
}

#[test]
fn the_ring_keeps_killed_text_as_the_buffer_held_it() {
    // A CRLF file is held with LF line breaks, and a file with both kinds as it is.
    for (contents, held) in [
        ("one\r\ntwo\r\n", "one\ntwo\n"),
        ("one\r\ntwo\n", "one\r\ntwo\n"),
    ] {
        let mut e = showing(contents);
        let call = call(&mut e, A);
        let all = call.snapshot.text.to_string();
        assert_eq!(all, held);
        let outcome = ScriptOutcome {
            changes: ChangeSet::replace(0..all.len(), "").unwrap(),
            ..acting([Action::Copy(vec![all.clone()]), kill(&[&all], Join::New)])
        };
        done(&mut e, &call, outcome);
        assert_eq!(ring(&told(&mut e, A)), [[held], [held]]);
    }
}

// Pages.

/// Ten lines of two characters, line `n` starting at `3 * n`.
const TEN: &str = "l0\nl1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9";

fn sized(e: &mut Editor, rows: usize) {
    e.handle(Event::Viewport { session: A, rows });
}

/// The first line shown and the line of the primary cursor.
fn place(e: &Editor) -> (usize, usize) {
    let line = buffer_of(e, A).buffer().text().line_of(cursor(e, A));
    (e.first_line(A).unwrap(), line)
}

/// Pages one way until refused, returning each place on the way.
fn pages(e: &mut Editor, key: &str, edge: &str) -> Vec<(usize, usize)> {
    let mut places = Vec::new();
    for _ in 0..20 {
        let before = (place(e), selection(e, A));
        let effects = press(e, A, key);
        if !effects.is_empty() {
            assert_eq!(messages(&effects), [(A, edge.to_owned())]);
            assert_eq!((place(e), selection(e, A)), before);
            return places;
        }
        places.push(place(e));
    }
    panic!("{key} is never refused: {places:?}");
}

/// The places after each page, as the first line shown and the cursor's line.
type Places = &'static [(usize, usize)];

#[test]
fn a_page_is_the_height_less_two_lines_and_the_cursor_moves_only_to_stay_in_view() {
    // With one or two rows, as with three, a page is one line.
    const BY_ONE: Places = &[
        (1, 1),
        (2, 2),
        (3, 3),
        (4, 4),
        (5, 5),
        (6, 6),
        (7, 7),
        (8, 8),
        (9, 9),
    ];
    let cases: [(usize, Places, Places); 4] = [
        (
            1,
            BY_ONE,
            &[
                (8, 8),
                (7, 7),
                (6, 6),
                (5, 5),
                (4, 4),
                (3, 3),
                (2, 2),
                (1, 1),
                (0, 0),
            ],
        ),
        (
            2,
            // The end comes into view a line sooner for each line more that shows.
            BY_ONE.split_at(8).0,
            &[
                (7, 8),
                (6, 7),
                (5, 6),
                (4, 5),
                (3, 4),
                (2, 3),
                (1, 2),
                (0, 1),
            ],
        ),
        (
            3,
            BY_ONE.split_at(7).0,
            &[(6, 7), (5, 7), (4, 6), (3, 5), (2, 4), (1, 3), (0, 2)],
        ),
        (5, &[(3, 3), (6, 6)], &[(3, 6), (0, 4)]),
    ];
    for (rows, down, up) in cases {
        let mut e = showing(TEN);
        sized(&mut e, rows);
        assert_eq!(pages(&mut e, "C-v", "End of buffer"), down, "{rows}");
        assert_eq!(pages(&mut e, "M-v", "Beginning of buffer"), up, "{rows}");
    }
}

#[test]
fn paging_scrolls_while_the_cursor_stays_if_it_remains_in_view() {
    let mut e = showing(TEN);
    sized(&mut e, 5);
    press(&mut e, A, "C-n C-n C-n C-n C-f");
    assert!(press(&mut e, A, "C-v").is_empty());
    assert_eq!((e.first_line(A), cursor(&e, A)), (Some(3), 13));
    assert!(press(&mut e, A, "M-v").is_empty());
    assert_eq!((e.first_line(A), cursor(&e, A)), (Some(0), 13));
}

#[test]
fn an_empty_buffer_cannot_be_paged() {
    let mut e = scripted();
    assert!(said(&press(&mut e, A, "C-v"), A, "End of buffer"));
    assert!(said(&press(&mut e, A, "M-v"), A, "Beginning of buffer"));
}

#[test]
fn all_cursors_page_by_as_many_lines_keeping_their_columns() {
    // Lines start at 0, 5, 7, 12, 15 and 20.
    let mut e = showing("abcd\nx\nabcd\nab\nabcd\nabcd");
    sized(&mut e, 4);
    // Column 3 of the first line and of the third.
    select(&mut e, A, &[(3, 3), (10, 10)]);
    press(&mut e, A, "C-v");
    assert_eq!(e.first_line(A), Some(2));
    assert_eq!(selection(&e, A), cursors(&[10, 18]));
    sized(&mut e, 3);
    press(&mut e, A, "C-v");
    // A short line takes a cursor to its end.
    assert_eq!(e.first_line(A), Some(3));
    assert_eq!(selection(&e, A), cursors(&[14, 23]));
}

#[test]
fn cursors_that_cannot_page_as_far_stop_at_the_last_or_first_line() {
    let mut e = showing(TEN);
    sized(&mut e, 5);
    select(&mut e, A, &[(0, 0), (24, 24), (27, 27)]);
    press(&mut e, A, "C-v");
    // The last two meet on the last line.
    assert_eq!(selection(&e, A), cursors(&[9, 27]));
    press(&mut e, A, "C-v");
    assert_eq!(selection(&e, A), cursors(&[18, 27]));
    // The end is in view.
    assert!(said(&press(&mut e, A, "C-v"), A, "End of buffer"));

    select(&mut e, A, &[(27, 27), (3, 3)]);
    assert_eq!(e.first_line(A), Some(6));
    press(&mut e, A, "M-v");
    // The primary one has to go up to line 7, and the other as far as there is.
    let moved = [SelectionRange::cursor(0), SelectionRange::cursor(21)];
    assert_eq!(e.first_line(A), Some(3));
    assert_eq!(selection(&e, A).ranges(), moved);
    assert_eq!(cursor(&e, A), 21);
}

#[test]
fn paging_selects_from_the_mark() {
    let mut e = showing(TEN);
    sized(&mut e, 5);
    mark_at(&mut e, A, &[1]);
    press(&mut e, A, "C-v");
    assert_eq!(selection(&e, A), ranges(&[(1, 10)]));
    press(&mut e, A, "C-v");
    assert_eq!(selection(&e, A), ranges(&[(1, 19)]));
    // The cursor is still in view, so only the window moves.
    press(&mut e, A, "M-v");
    assert_eq!((e.first_line(A), cursor(&e, A)), (Some(3), 19));
    press(&mut e, A, "M-v");
    assert_eq!((e.first_line(A), cursor(&e, A)), (Some(0), 13));
    assert_eq!(selection(&e, A), ranges(&[(1, 13)]));
    assert!(told(&mut e, A).mark_active);
}

// Tabs.

#[test]
fn a_tab_is_inserted_at_every_cursor_over_any_selection_and_undone_at_once() {
    let mut e = showing("abcd");
    select(&mut e, A, &[(0, 0), (1, 3)]);
    press(&mut e, A, "TAB");
    assert_eq!(text(&e, A), "\ta\td");
    assert_eq!(selection(&e, A), cursors(&[1, 3]));
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "abcd");
}

#[test]
fn tab_in_a_prompt_chooses_a_candidate_instead() {
    let mut e = scripted();
    run(&mut e, A, acting([asking("y", "yes")]));
    press(&mut e, A, "TAB");
    assert_eq!(e.session(A).unwrap().prompt().unwrap().input(), "yes");
    assert_eq!(text(&e, A), "");
}

// What ends one thing or another.

#[test]
fn a_kill_of_nothing_is_not_something_to_join() {
    let mut e = scripted();
    killed(&mut e, A, "old");
    press(&mut e, A, "C-f");
    run(&mut e, A, acting([kill(&[""], Join::New)]));
    assert_eq!(told(&mut e, A).previous, None);
}

#[test]
fn a_copy_after_a_kill_in_one_command_is_not_joined() {
    let mut e = scripted();
    let copy = Action::Copy(pieces(&["two"]));
    run(&mut e, A, acting([kill(&["one"], Join::New), copy]));
    assert_eq!(told(&mut e, A).previous, None);
}

#[test]
fn opening_a_file_ends_what_the_command_before_did() {
    let mut e = showing("one");
    open(&mut e, A, "/other", "two");
    killed(&mut e, A, "one");
    open(&mut e, A, "/file", "");
    assert_eq!(told(&mut e, A).previous, None);
}

#[test]
fn asking_for_a_command_there_is_none_of_ends_what_the_one_before_did() {
    let mut e = scripted();
    killed(&mut e, A, "one");
    e.handle(Event::Invoke {
        session: A,
        command: "no-such".to_owned(),
    });
    assert_eq!(told(&mut e, A).previous, None);
}

#[test]
fn giving_up_on_a_command_ends_selecting() {
    let mut e = showing("one");
    mark_at(&mut e, A, &[0]);
    call(&mut e, A);
    press(&mut e, A, "C-g");
    let next = told(&mut e, A);
    assert!(!next.mark_active);
    assert_eq!(next.mark, Some(cursors(&[0])));

    // In a prompt's input too.
    run(&mut e, A, acting([asking("y", "yes")]));
    mark_at(&mut e, A, &[0]);
    call(&mut e, A);
    press(&mut e, A, "C-g");
    assert!(!told(&mut e, A).mark_active);
}

#[test]
fn quitting_a_prompt_ends_selecting_behind_it() {
    let mut e = showing("one");
    mark_at(&mut e, A, &[0]);
    run(&mut e, A, acting([asking("", "yes")]));
    press(&mut e, A, "C-g");
    let next = told(&mut e, A);
    assert!(next.prompt.is_none());
    assert!(!next.mark_active);
}

#[test]
fn a_command_whose_buffer_leaves_the_window_does_not_select_in_the_next() {
    let mut e = showing("one");
    let effects = e.handle(Event::OpenFile {
        session: A,
        path: "/slow".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let call = call(&mut e, A);
    e.handle(read(request, "/slow", "two"));
    done(&mut e, &call, activating(true));
    assert!(!told(&mut e, A).mark_active);
}

#[test]
fn choosing_a_candidate_ends_selecting_in_the_input() {
    let mut e = scripted();
    run(&mut e, A, acting([asking("y", "yes")]));
    mark_at(&mut e, A, &[0]);
    press(&mut e, A, "TAB");
    assert!(!told(&mut e, A).mark_active);
}
