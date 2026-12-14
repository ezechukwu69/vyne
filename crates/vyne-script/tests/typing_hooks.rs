//! The hooks that follow typing, which run beside it.

use crate::common;

use std::thread;
use std::time::{Duration, Instant};

use common::*;
use vyne_core::*;

#[test]
fn a_hook_that_never_returns_delays_no_key_and_is_turned_off() {
    let mut s = Server::new();
    s.eval("(add-hook! 'text-changed-hook 'spin (lambda (cx) (let loop () (loop))))")
        .unwrap();
    for _ in 0..50 {
        s.press(A, "x");
        assert!(!s.waiting(A), "a key waits for the hook");
    }
    assert_eq!(s.text(), "x".repeat(50));

    let began = Instant::now();
    let mut said = Vec::new();
    while !said.iter().any(|text: &String| text.contains("turned off")) {
        assert!(began.elapsed() < Duration::from_secs(30), "{said:?}");
        thread::sleep(Duration::from_millis(100));
        s.scripts.stop_overdue(Duration::from_millis(50));
        s.take_reports();
        said.extend(s.heard());
        // Something for the next run to be owed.
        s.press(A, "x");
    }
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("turned off text-changed-hook: ran longer than"),
        "{said:?}"
    );
    assert!(!s.editor.modes().is_hooked("text-changed-hook"));

    // The threads it held run tasks again.
    s.define("say", "(message! cx (car (command-data cx)))");
    s.command(
        "go",
        "C-t",
        "(start-task! cx \"t\" \"say\" (lambda () \"done\"))",
    );
    s.run("C-t");
    while !s.heard().contains(&"done".to_owned()) {
        s.next_report();
    }
}

#[test]
fn a_hook_s_edits_are_kept_only_for_the_text_it_read_and_set_off_no_more() {
    let mut s = Server::new();
    s.eval(
        "(add-hook! 'text-changed-hook 'mark
           (lambda (cx)
             (message! cx \"ran\")
             (replace! cx (buffer-size cx) (buffer-size cx) \"!\")))",
    )
    .unwrap();
    // Typed before anything is heard from the first run, which read only the first.
    s.press(A, "a b c");
    assert_eq!(s.text(), "abc");
    s.next_report();
    assert_eq!(s.text(), "abc", "stale edits are dropped");
    // One run for all that was typed meanwhile.
    s.next_report();
    assert_eq!(s.text(), "abc!");
    thread::sleep(Duration::from_millis(200));
    s.take_reports();
    assert_eq!(s.text(), "abc!");
    assert_eq!(s.heard(), ["ran", "ran"]);
}

#[test]
fn moving_and_pausing_have_hooks_of_their_own() {
    let mut s = Server::new();
    s.press(A, "a b");
    s.eval(
        "(add-hook! 'cursor-moved-hook 'say (lambda (cx) (message! cx \"moved\")))
         (add-hook! 'idle-hook 'say (lambda (cx) (message! cx \"idle\")))",
    )
    .unwrap();
    s.press(A, "C-b");
    s.next_report();
    assert_eq!(s.heard(), ["moved"]);
    s.send(Event::Paused);
    s.next_report();
    assert_eq!(s.heard(), ["idle"]);
    // Nothing done since, so no pause to speak of.
    s.send(Event::Paused);
    thread::sleep(Duration::from_millis(200));
    s.take_reports();
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn a_hook_that_asks_for_what_only_a_command_may_is_turned_off() {
    let mut s = Server::new();
    s.eval("(add-hook! 'text-changed-hook 'save (lambda (cx) (run-command! cx 'undo)))")
        .unwrap();
    for _ in 0..3 {
        s.press(A, "x");
        s.next_report();
    }
    assert_eq!(
        s.heard(),
        ["turned off text-changed-hook: it asked for what only a command may"]
    );
    assert_eq!(s.text(), "xxx");
}

#[test]
fn a_hook_after_commands_is_told_the_last_one() {
    let mut s = Server::new();
    s.eval("(add-hook! 'post-command-hook 'say (lambda (cx) (message! cx (car (hook-data cx)))))")
        .unwrap();
    s.command("go", "C-t", "(replace! cx 0 0 \"!\")");
    s.press(A, "a");
    s.next_report();
    assert_eq!(s.heard(), ["self-insert-command"]);
    s.run("C-t");
    // Its report may come while the command settles, or after.
    let mut heard = s.heard();
    while heard.is_empty() {
        s.next_report();
        heard = s.heard();
    }
    assert_eq!(heard, ["go"]);
}

#[test]
fn a_slow_segment_delays_no_key_and_keeps_what_it_said() {
    let mut s = Server::new();
    s.status = true;
    s.eval(
        "(define slow #f)
         (define-status-segment! 'size 'right 5
           (lambda (cx)
             (when slow (let loop () (loop)))
             (number->string (buffer-size cx))))",
    )
    .unwrap();
    let read = |s: &Server| {
        let buffer = s.editor.session(A).unwrap().window().buffer;
        let open = s.editor.buffer(buffer).unwrap();
        open.segment("size").map(str::to_owned)
    };
    s.press(A, "x");
    s.send(Event::Paused);
    while read(&s).as_deref() != Some("1") {
        s.next_report();
    }
    s.eval("(set! slow #t)").unwrap();
    for _ in 0..20 {
        s.press(A, "x");
        s.send(Event::Paused);
        assert!(!s.waiting(A), "a key waits for the segment");
    }
    assert_eq!(s.text(), "x".repeat(21));
    assert_eq!(read(&s).as_deref(), Some("1"));
    // A segment taken off leaves nothing behind.
    s.scripts.stop_overdue(Duration::ZERO);
    s.eval("(remove-status-segment! 'size)").unwrap();
    assert_eq!(read(&s), None);
    assert!(s.editor.segments().iter().all(|one| one.name != "size"));
}

#[test]
fn a_segment_says_its_text_in_faces() {
    let mut s = Server::new();
    s.status = true;
    s.eval(
        "(define-status-segment! 'size 'right 5
           (lambda (cx) (list (list (number->string (buffer-size cx)) 'accent) (list \" long\"))))
         (define-status-segment! 'wrong 'right 5 (lambda (cx) (list \"one\" 2)))",
    )
    .unwrap();
    let buffer = s.editor.session(A).unwrap().window().buffer;
    s.press(A, "x");
    s.send(Event::Paused);
    while s.editor.buffer(buffer).unwrap().segment("size") != Some("1 long") {
        s.next_report();
    }
    let open = s.editor.buffer(buffer).unwrap();
    assert_eq!(open.segment("size"), Some("1 long"));
    let spans = open.segment_spans("size").iter();
    let spans: Vec<_> = spans.map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(spans, [("1", "accent"), (" long", "")]);
    // What is neither text nor spans says so, and stops none of the others.
    assert_eq!(open.segment("wrong"), Some("wrong: not text"));
    assert!(open.segment_spans("wrong").is_empty());
}

#[test]
fn the_wheel_runs_the_hook_for_movement_and_a_hook_may_start_a_task() {
    let mut s = Server::new();
    s.send(Event::Viewport {
        session: A,
        rows: 10,
    });
    s.open(A, "/f", &"line\n".repeat(30));
    s.define(
        "say",
        "(message! cx (string-append \"task \" (car (command-data cx))))",
    );
    s.eval(
        "(add-hook! 'cursor-moved-hook 'wheel
           (lambda (cx)
             (define window (current-window cx))
             (message! cx (string-append \"top \" (number->string (window-first-line cx window))))
             (start-task! cx \"t\" \"say\" (lambda () \"done\"))))",
    )
    .unwrap();
    // What is said by the time the hook and its task have both spoken (two messages), or
    // after ten seconds; then a little longer, for any that should not come.
    let heard = |s: &mut Server| {
        let mut said = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while said.len() < 2 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
            s.take_reports();
            said.extend(s.heard());
        }
        thread::sleep(Duration::from_millis(200));
        s.take_reports();
        said.extend(s.heard());
        said
    };
    // The cursor moved, and the hook began a task, whose command ran.
    s.run("C-n");
    assert_eq!(heard(&mut s), ["top 0", "task done"]);
    // The wheel moves the window and not the cursor: the hook runs as well.
    s.send(Event::Scroll {
        session: A,
        window: None,
        lines: 12,
        offset: 0,
    });
    // (A command that then runs scrolls the view back to the cursor, and the hook is told again.)
    assert_eq!(heard(&mut s)[..2], ["top 12", "task done"]);
    assert!(s.editor.modes().is_hooked("cursor-moved-hook"));
}
