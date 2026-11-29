//! Incremental search, with its jobs run here: at once, or when a test says so.

mod common;

use std::collections::VecDeque;

use common::*;
use vyne_core::*;

/// A command a "script" defines, to read and set the mark.
const MARK: &str = "test-mark";

/// An editor with the search keys, and the jobs it has asked for and not been
/// answered.
struct Searching {
    editor: Editor,
    /// The jobs not yet run, oldest first.
    jobs: VecDeque<SearchJob>,
    /// Whether a job is answered as soon as it is asked for.
    prompt: bool,
    said: Vec<(SessionId, String)>,
    cancelled: Vec<RequestId>,
}

/// Two sessions showing a file with these contents.
fn searching(contents: &str) -> Searching {
    let mut editor = editor(&[1, 2]);
    let definitions = vec![Definition {
        name: MARK.to_owned(),
        description: "A command of the tests.".to_owned(),
        category: "test".to_owned(),
        example: "C-g".to_owned(),
        interactive: true,
        runs: Runs::Script,
    }];
    assert!(editor.handle(Event::Define { definitions }).is_empty());
    let global = [
        ("C-s", "isearch-forward"),
        ("C-r", "isearch-backward"),
        ("C-M-s", "isearch-forward-regexp"),
        ("C-M-r", "isearch-backward-regexp"),
    ];
    let within = [
        ("C-s", "isearch-forward"),
        ("C-r", "isearch-backward"),
        ("DEL", "isearch-delete-char"),
        ("RET", "isearch-exit"),
        ("M-r", "isearch-toggle-regexp"),
        ("M-c", "isearch-toggle-case-fold"),
        ("M-p", "isearch-ring-retreat"),
        ("M-n", "isearch-ring-advance"),
    ];
    let bindings = global
        .iter()
        .map(|&bound| (None, bound))
        .chain(within.iter().map(|&bound| (Some(SEARCH_KEYS), bound)))
        .map(|(keymap, (keys, command))| Binding {
            keymap: keymap.map(str::to_owned),
            keys: keys.to_owned(),
            command: command.to_owned(),
        })
        .collect();
    assert!(editor.handle(Event::Bind { bindings }).is_empty());
    for session in [A, B] {
        open(&mut editor, session, "/f", contents);
    }
    Searching {
        editor,
        jobs: VecDeque::new(),
        prompt: true,
        said: Vec::new(),
        cancelled: Vec::new(),
    }
}

impl Searching {
    fn send(&mut self, event: Event) {
        let effects = self.editor.handle(event);
        self.take(effects);
        while self.prompt && !self.jobs.is_empty() {
            self.answer();
        }
    }

    fn take(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Search(job) => self.jobs.push_back(*job),
                Effect::CancelSearch { request } => self.cancelled.push(request),
                Effect::Message { session, text } => self.said.push((session, text)),
                _ => {}
            }
        }
    }

    /// Runs the oldest job and gives the editor what it came to.
    fn answer(&mut self) {
        let job = self.jobs.pop_front().expect("a job");
        // A job nobody wants gives up.
        let wanted = !self.cancelled.contains(&job.request);
        let report = job.run(|| !wanted);
        assert_eq!(report.is_some(), wanted, "{job:?}");
        if let Some(report) = report {
            let (session, request) = (job.session, job.request);
            let effects = self.editor.handle(Event::Searched {
                session,
                request,
                report,
            });
            self.take(effects);
        }
    }

    fn answer_all(&mut self) {
        while !self.jobs.is_empty() {
            self.answer();
        }
    }

    fn press(&mut self, keys: &str) {
        for key in Key::sequence(keys).unwrap() {
            self.send(Event::Key { session: A, key });
        }
    }

    /// Types characters one key at a time.
    fn typed(&mut self, text: &str) {
        for c in text.chars() {
            let key = Key::new(KeyCode::Char(c));
            self.send(Event::Key { session: A, key });
        }
    }

    /// Types for the other session.
    fn others(&mut self, keys: &str) {
        let effects = press(&mut self.editor, B, keys);
        self.take(effects);
    }

    fn invoke(&mut self, command: &str) {
        self.send(Event::Invoke {
            session: A,
            command: command.to_owned(),
        });
    }

    fn paste(&mut self, text: &str) {
        self.send(Event::Text {
            session: A,
            text: text.to_owned(),
        });
    }

    fn status(&self) -> SearchStatus<'_> {
        self.editor.search(A).expect("a search")
    }

    fn over(&self) -> bool {
        self.editor.search(A).is_none()
    }

    /// The match the search is at.
    fn found(&self) -> Option<(usize, usize)> {
        let current = self.status().current;
        current.map(|found| (found.start, found.end))
    }

    /// The cursor, and the match the search is at.
    fn at(&self) -> (usize, Option<(usize, usize)>) {
        (self.cursor(), self.found())
    }

    fn cursor(&self) -> usize {
        cursor(&self.editor, A)
    }

    fn query(&self) -> &str {
        self.status().query
    }

    fn goto(&mut self, at: usize) {
        select(&mut self.editor, A, &[(at, at)]);
    }

    /// Runs the script command, which is told the mark, and answers it with this.
    fn script(&mut self, outcome: ScriptOutcome) -> ScriptCall {
        let effects = self.editor.handle(Event::Invoke {
            session: A,
            command: MARK.to_owned(),
        });
        let [Effect::RunScript(call)] = &effects[..] else {
            panic!("{effects:?}");
        };
        let call = call.as_ref().clone();
        self.send(Event::ScriptDone {
            ticket: call.ticket,
            result: Ok(outcome),
        });
        call
    }

    /// The marked place, if there is one.
    fn mark(&mut self) -> Option<usize> {
        let call = self.script(ScriptOutcome::default());
        call.mark.map(|selection| selection.primary().head)
    }
}

const TEXT: &str = "one two\nTwo three\nfour two\n";
// Where "two" starts: in the first line, capitalised in the second, in the third.
const FIRST: usize = 4;
const CAPITAL: usize = 8;
const LAST: usize = 23;

#[test]
fn typing_finds_the_next_match_and_repeating_goes_on_and_round() {
    let mut s = searching(TEXT);
    s.press("C-s");
    assert_eq!(s.at(), (0, None));
    s.typed("t");
    assert_eq!(s.at(), (FIRST + 1, Some((FIRST, FIRST + 1))));
    s.typed("wo");
    assert_eq!(s.at(), (FIRST + 3, Some((FIRST, FIRST + 3))));
    assert_eq!(s.query(), "two");
    let status = s.status();
    assert!(status.forward && status.folds && !status.regex);
    assert_eq!((status.number, status.total), (Some(1), Some(3)));
    s.press("C-s");
    assert_eq!(s.at(), (CAPITAL + 3, Some((CAPITAL, CAPITAL + 3))));
    assert_eq!(s.status().number, Some(2));
    s.press("C-s");
    assert_eq!(s.at(), (LAST + 3, Some((LAST, LAST + 3))));
    // Nothing further: the cursor stays, and the next C-s starts over.
    s.press("C-s");
    assert!(s.status().failing && !s.status().wrapped);
    assert_eq!(s.at(), (LAST + 3, Some((LAST, LAST + 3))));
    s.press("C-s");
    assert!(!s.status().failing && s.status().wrapped);
    assert_eq!(s.at(), (FIRST + 3, Some((FIRST, FIRST + 3))));
    assert_eq!(s.status().number, Some(1));
    s.press("RET");
    assert!(s.over());
    assert_eq!(s.cursor(), FIRST + 3);
    assert_eq!(text(&s.editor, A), TEXT);
    assert!(s.said.is_empty(), "{:?}", s.said);
    // Where it began is marked.
    assert_eq!(s.mark(), Some(0));
}

#[test]
fn searching_backward_puts_the_cursor_at_the_start_of_a_match() {
    let mut s = searching(TEXT);
    s.goto(TEXT.len());
    s.press("C-r");
    s.typed("tw");
    assert!(!s.status().forward);
    assert_eq!(s.at(), (LAST, Some((LAST, LAST + 2))));
    // The match stays while it still matches.
    s.typed("o");
    assert_eq!(s.at(), (LAST, Some((LAST, LAST + 3))));
    s.press("C-r");
    assert_eq!(s.at(), (CAPITAL, Some((CAPITAL, CAPITAL + 3))));
    s.press("C-r C-r");
    assert!(s.status().failing);
    assert_eq!(s.cursor(), FIRST);
    s.press("C-r");
    assert!(s.status().wrapped && !s.status().failing);
    assert_eq!(s.at(), (LAST, Some((LAST, LAST + 3))));
}

#[test]
fn a_backward_search_begins_with_what_ends_where_the_cursor_was() {
    let mut s = searching(TEXT);
    // Inside the first "two".
    s.goto(FIRST + 2);
    s.press("C-r");
    s.paste("two");
    assert!(s.status().failing);
    assert_eq!(s.at(), (FIRST + 2, None));
    s.press("C-g C-g C-r");
    // A match found before it grew past the cursor is kept.
    s.typed("two");
    assert_eq!(s.at(), (FIRST, Some((FIRST, FIRST + 3))));
}

#[test]
fn turning_round_moves_to_the_other_end_of_the_match() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.press("C-r");
    assert_eq!(s.at(), (FIRST, Some((FIRST, FIRST + 3))));
    assert!(!s.status().forward);
    s.press("C-r");
    assert!(s.status().failing);
    // Turning when it has failed looks again from the match it is at.
    s.press("C-s");
    assert!(!s.status().failing);
    assert_eq!(s.at(), (FIRST + 3, Some((FIRST, FIRST + 3))));
    s.press("C-s");
    assert_eq!(s.at(), (CAPITAL + 3, Some((CAPITAL, CAPITAL + 3))));
}

#[test]
fn deleting_takes_back_one_step_at_a_time() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.press("C-s C-s C-s C-s");
    assert!(s.status().wrapped);
    s.press("DEL");
    assert!(s.status().failing && !s.status().wrapped);
    assert_eq!(s.cursor(), LAST + 3);
    s.press("DEL");
    assert!(!s.status().failing);
    assert_eq!(s.at(), (LAST + 3, Some((LAST, LAST + 3))));
    s.press("DEL DEL");
    assert_eq!(s.at(), (FIRST + 3, Some((FIRST, FIRST + 3))));
    assert_eq!(s.status().total, Some(3));
    s.press("DEL");
    assert_eq!(s.query(), "tw");
    assert_eq!(s.found(), Some((FIRST, FIRST + 2)));
    s.press("DEL DEL");
    assert_eq!((s.query(), s.at()), ("", (0, None)));
    assert_eq!(s.status().total, None);
    assert!(s.status().marked.is_empty());
    // There is nothing before that.
    s.press("DEL");
    assert_eq!(s.query(), "");
    assert_eq!(text(&s.editor, A), TEXT);
}

#[test]
fn quitting_gives_up_the_failure_first_and_then_the_search() {
    let lines: String = (0..100).map(|n| format!("line {n}\n")).collect();
    let mut s = searching(&lines);
    s.send(Event::Viewport {
        session: A,
        rows: 10,
    });
    // On the fourth line, with the window starting part way down the first.
    s.goto(21);
    s.send(Event::Scroll {
        session: A,
        window: None,
        lines: 0,
        offset: 7,
    });
    assert_eq!(s.editor.scroll_offset(A), Some(7));
    s.press("C-s");
    s.typed("line 90");
    let found = s.at();
    assert!(s.editor.first_line(A).unwrap() > 50);
    assert_eq!(s.editor.scroll_offset(A), Some(0));
    s.typed("zz");
    assert!(s.status().failing);
    s.press("C-g");
    assert_eq!((s.query(), s.at()), ("line 90", found));
    assert!(!s.status().failing);
    assert!(s.said.is_empty(), "{:?}", s.said);
    s.press("C-g");
    assert!(s.over());
    assert_eq!(s.cursor(), 21);
    assert_eq!(s.editor.first_line(A), Some(0));
    assert_eq!(s.editor.scroll_offset(A), Some(7));
    assert_eq!(s.said, [(A, "Quit".to_owned())]);
    assert_eq!(s.mark(), None);
}

#[test]
fn only_the_primary_cursor_searches_and_quitting_brings_the_others_back() {
    let mut s = searching(TEXT);
    select(&mut s.editor, A, &[(0, 1), (8, 8)]);
    let before = selection(&s.editor, A);
    s.press("C-s");
    assert_eq!(selection(&s.editor, A).ranges().len(), 1);
    s.typed("four");
    s.press("C-g");
    assert_eq!(selection(&s.editor, A), before);
    s.press("C-s");
    s.typed("four");
    s.press("RET");
    assert_eq!(selection(&s.editor, A).ranges().len(), 1);
}

#[test]
fn a_search_extends_the_selection_under_way() {
    let mut s = searching(TEXT);
    s.goto(1);
    s.script(ScriptOutcome {
        mark: Some(Selection::cursor(1)),
        mark_active: Some(true),
        ..ScriptOutcome::default()
    });
    s.press("C-s");
    s.typed("three");
    s.press("RET");
    let primary = selection(&s.editor, A).primary();
    assert_eq!((primary.anchor, primary.head), (1, 17));
    // The mark stays where it was.
    assert_eq!(s.mark(), Some(1));
}

#[test]
fn case_matters_once_a_capital_is_typed_or_when_asked() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("Tw");
    assert!(!s.status().folds);
    assert_eq!(s.found(), Some((CAPITAL, CAPITAL + 2)));
    s.press("DEL DEL");
    assert!(s.status().folds);
    s.typed("t");
    assert_eq!(s.found(), Some((FIRST, FIRST + 1)));
    // Asked, it matters for a query without one.
    s.press("M-c");
    assert!(!s.status().folds);
    s.typed("wo");
    s.press("C-s");
    assert_eq!(s.found(), Some((LAST, LAST + 3)));
    assert_eq!(s.status().total, Some(2));
    s.press("M-c");
    assert!(s.status().folds);
    assert_eq!(s.status().total, Some(3));
}

#[test]
fn a_pattern_not_yet_finished_keeps_the_match_it_had() {
    let mut s = searching(TEXT);
    s.press("C-M-s");
    s.typed("t");
    let before = s.at();
    s.typed("(");
    let status = s.status();
    assert!(status.regex && !status.failing);
    assert!(status.error.is_some(), "{status:?}");
    assert_eq!(status.total, None);
    assert_eq!(s.at(), before);
    // There is nowhere to go on to.
    s.press("C-s");
    assert_eq!(s.at(), before);
    s.typed("w|h)ree");
    assert_eq!(s.status().error, None);
    assert_eq!(s.found(), Some((12, 17)));
    // Taken as text, the same query is not there.
    s.press("M-r");
    assert!(!s.status().regex && s.status().failing);
    s.press("M-r");
    assert!(!s.status().failing);
    assert_eq!(s.found(), Some((12, 17)));
    assert!(s.said.is_empty(), "{:?}", s.said);
}

#[test]
fn earlier_search_strings_come_back() {
    let mut s = searching(TEXT);
    // With nothing to go back to.
    s.press("C-s C-s M-p M-n");
    assert_eq!(s.query(), "");
    s.press("C-g");
    for query in ["one", "four", "one"] {
        s.press("C-s");
        s.typed(query);
        s.press("RET M-<");
    }
    s.press("C-s C-s");
    assert_eq!((s.query(), s.found()), ("one", Some((0, 3))));
    s.press("C-g C-g C-s M-p");
    assert_eq!(s.query(), "one");
    // The one used twice is kept once.
    s.press("M-p");
    assert_eq!((s.query(), s.found()), ("four", Some((18, 22))));
    s.press("M-p");
    assert_eq!(s.query(), "four");
    s.press("M-n");
    assert_eq!(s.query(), "one");
    s.press("M-n");
    assert_eq!(s.query(), "one");
}

#[test]
fn other_keys_end_the_search_and_do_what_they_do() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.press("C-f");
    assert!(s.over());
    assert_eq!(s.cursor(), FIRST + 4);
    assert_eq!(s.mark(), Some(0));
    // The first key of a sequence ends it, and the sequence runs.
    s.press("M-< C-s");
    s.typed("four");
    s.press("C-x");
    assert!(s.over());
    s.press("u");
    assert_eq!(s.cursor(), LAST - 1);
    // Searching by name goes on with the search.
    s.press("M-< C-s");
    s.typed("two");
    s.invoke("isearch-forward");
    assert_eq!(s.found(), Some((CAPITAL, CAPITAL + 3)));
    // Any other command run by name ends it.
    s.invoke("move-beginning-of-line");
    assert!(s.over());
    assert_eq!(s.cursor(), CAPITAL);
    assert_eq!(text(&s.editor, A), TEXT);
}

#[test]
fn a_command_bound_in_a_search_that_does_not_search_ends_it() {
    let mut s = searching(TEXT);
    let bindings = vec![Binding {
        keymap: Some(SEARCH_KEYS.to_owned()),
        keys: "C-e".to_owned(),
        command: "move-end-of-line".to_owned(),
    }];
    s.send(Event::Bind { bindings });
    s.press("C-s");
    s.typed("tw");
    s.press("C-e");
    assert!(s.over());
    assert_eq!(s.cursor(), CAPITAL - 1);
}

#[test]
fn pasted_text_is_searched_for_with_line_ends_as_spaces() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.paste("two\r\nf");
    assert_eq!(s.query(), "two f");
    assert!(s.status().failing);
    s.press("DEL");
    s.paste(&"x".repeat(QUERY_BYTES + 1));
    assert_eq!(s.query(), "");
    assert!(s.said.last().unwrap().1.contains("at most 1024 bytes"));
    assert_eq!(text(&s.editor, A), TEXT);
}

#[test]
fn the_matches_near_the_current_one_are_marked() {
    let lines = "aa\n".repeat(100);
    let mut s = searching(&lines);
    s.send(Event::Viewport {
        session: A,
        rows: 2,
    });
    s.goto(150);
    s.press("C-s");
    s.typed("a");
    // Two lines each side of the match's.
    let marked: Vec<usize> = s.status().marked.iter().map(|m| m.start).collect();
    let expected: Vec<usize> = (48..53).flat_map(|line| [line * 3, line * 3 + 1]).collect();
    assert_eq!(marked, expected);
    assert_eq!(s.status().total, Some(200));
    assert!(!s.status().more);
}

#[test]
fn matches_far_into_a_long_stretch_are_marked_too() {
    // More text than one call of the scanner reads lies between the two.
    let between = format!("{}\n", "x".repeat(1000)).repeat(100);
    let mut s = searching(&format!("q\n{between}q\n"));
    s.send(Event::Viewport {
        session: A,
        rows: 200,
    });
    s.press("C-s");
    s.typed("q");
    assert_eq!(s.status().marked.len(), 2);
}

#[test]
fn more_matches_than_are_counted_are_said_to_be_more() {
    let mut s = searching(&"a".repeat(MATCHES + 1));
    s.press("C-s");
    s.typed("a");
    let status = s.status();
    assert_eq!((status.total, status.more), (Some(MATCHES), true));
    assert_eq!(status.number, Some(1));
}

#[test]
fn input_waits_while_a_search_looks_and_c_g_does_not() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.prompt = false;
    s.press("C-s");
    assert!(s.status().pending);
    s.press("C-s RET C-f");
    assert_eq!(s.editor.session(A).unwrap().waiting(), 3);
    // Others go on.
    s.others("C-f");
    assert_eq!(cursor(&s.editor, B), 1);
    // Each is taken up when what came before is answered.
    s.answer();
    assert!(s.status().pending);
    assert_eq!(s.editor.session(A).unwrap().waiting(), 2);
    s.answer_all();
    assert!(s.over());
    assert_eq!(s.cursor(), LAST + 4);
    assert_eq!(s.editor.session(A).unwrap().waiting(), 0);
}

#[test]
fn quitting_while_it_looks_returns_to_what_was_found_and_drops_what_waited() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.prompt = false;
    s.typed("x");
    s.press("C-s C-s");
    s.press("C-g");
    assert_eq!(s.query(), "two");
    assert!(!s.status().failing && !s.status().pending);
    assert_eq!(s.editor.session(A).unwrap().waiting(), 0);
    s.answer_all();
    assert_eq!((s.query(), s.found()), ("two", Some((FIRST, FIRST + 3))));
}

#[test]
fn a_text_changed_while_it_looks_is_looked_through_again() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.prompt = false;
    s.press("C-s");
    assert_eq!(s.jobs.len(), 1);
    s.others("M-< x RET");
    s.answer();
    assert!(s.status().pending, "the stale answer was not taken");
    s.answer_all();
    assert_eq!(s.at(), (CAPITAL + 5, Some((CAPITAL + 2, CAPITAL + 5))));
    assert_eq!(s.status().number, Some(2));
}

#[test]
fn an_edit_moves_the_match_and_renews_the_marks_and_count() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.prompt = false;
    s.others("M-< RET");
    let typed = Event::Text {
        session: B,
        text: "two".into(),
    };
    let effects = s.editor.handle(typed);
    s.take(effects);
    assert_eq!(s.found(), Some((FIRST + 4, FIRST + 7)));
    assert!(s.status().marked.is_empty() && s.status().total.is_none());
    s.answer_all();
    assert_eq!(s.status().total, Some(4));
    assert_eq!(s.status().marked.len(), 4);
    assert_eq!(s.status().number, Some(2));
}

#[test]
fn a_step_back_across_an_edit_returns_to_the_same_match() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.press("C-s C-s");
    // More than lies between the first match and the second.
    s.others("M-< x x x x x x");
    s.press("DEL");
    assert_eq!(s.at(), (CAPITAL + 9, Some((CAPITAL + 6, CAPITAL + 9))));
    assert_eq!(s.status().number, Some(2));
}

#[test]
fn a_step_back_to_a_match_that_has_gone_looks_further() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    s.press("C-s");
    // B deletes the first "two".
    s.others("M-< C-f C-f C-f C-f C-d C-d C-d");
    s.press("DEL");
    assert!(!s.status().failing);
    assert_eq!(s.found(), Some((CAPITAL - 3, CAPITAL)));
}

#[test]
fn a_search_ends_when_its_window_turns_away() {
    let mut s = searching(TEXT);
    let effects = s.editor.handle(Event::OpenFile {
        session: A,
        path: "/g".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    s.press("C-s");
    s.prompt = false;
    s.typed("two");
    assert_eq!(s.editor.session(A).unwrap().waiting(), 2);
    // The file asked for before the search began arrives during it.
    s.send(read(request, "/g", ""));
    assert!(s.over());
    assert_eq!(buffer_of(&s.editor, A).name(), "g");
    // What waited goes where the window now is.
    assert_eq!(s.editor.session(A).unwrap().waiting(), 0);
    assert!(text(&s.editor, A).starts_with("wo"));
    s.answer_all();
}

#[test]
fn opening_a_file_ends_the_search_first() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    open(&mut s.editor, B, "/g", "");
    s.send(Event::OpenFile {
        session: A,
        path: "/g".into(),
    });
    assert!(s.over());
    assert_eq!(buffer_of(&s.editor, A).name(), "g");
}

#[test]
fn ending_a_session_gives_up_its_search() {
    let mut s = searching(TEXT);
    s.prompt = false;
    s.press("C-s");
    s.typed("t");
    s.send(Event::SessionEnded { session: A });
    let request = s.jobs[0].request;
    assert!(s.cancelled.contains(&request));
    assert_eq!(s.jobs[0].run(|| true), None);
    s.answer_all();
}

#[test]
fn a_search_leaves_no_view_behind() {
    let mut s = searching(TEXT);
    let buffer = s.editor.session(A).unwrap().window().buffer;
    let views = |s: &Searching| {
        let held = s.editor.buffer(buffer).unwrap().buffer();
        (0..200)
            .filter(|&n| held.selection(ViewId(n)).is_some())
            .count()
    };
    let before = views(&s);
    s.press("C-s");
    s.typed("two");
    assert_eq!(views(&s), before + 3);
    s.press("C-g");
    assert_eq!(views(&s), before);
    for _ in 0..2 {
        s.press("C-s");
        s.typed("two");
        s.press("RET");
    }
    // The mark the second search set, and the one it replaced, are all that stay.
    assert_eq!(views(&s), before + 2);
    s.press("C-s");
    s.send(Event::SessionEnded { session: A });
    // The ended session's cursor and first line go too.
    assert_eq!(views(&s), before - 2);
}

#[test]
fn other_search_commands_need_a_search() {
    let mut s = searching(TEXT);
    for command in [
        "isearch-exit",
        "isearch-delete-char",
        "isearch-ring-retreat",
    ] {
        s.invoke(command);
        assert_eq!(s.said.pop().unwrap().1, "No search is under way");
        assert!(s.over());
    }
}

#[test]
fn a_prompt_cannot_be_searched() {
    let mut s = searching(TEXT);
    let prompt = PromptRequest {
        label: "Say: ".to_owned(),
        command: MARK.to_owned(),
        initial: "abc".to_owned(),
        candidates: Candidates::Listed(Vec::new()),
    };
    s.script(ScriptOutcome {
        actions: vec![Action::Prompt(Box::new(prompt))],
        ..ScriptOutcome::default()
    });
    s.press("C-s");
    assert!(s.over());
    assert_eq!(s.said.pop().unwrap().1, "Cannot search in a prompt");
}

#[test]
fn a_prompt_opened_by_name_ends_the_search() {
    let mut s = searching(TEXT);
    s.press("C-s");
    s.typed("two");
    // The script command that would open it is run by name.
    s.script(ScriptOutcome::default());
    assert!(s.over());
}
