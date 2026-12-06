//! Tasks: Scheme that runs beside commands, as `docs/decisions/0011-tasks.md` says.

use crate::common;

use std::time::Instant;

use common::*;
use vyne_core::*;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;

/// A server with a command that says what a task came to, and one that starts a task
/// of each body given.
fn server() -> Server {
    let mut s = Server::with(|engine| {
        engine.register_fn("panic!", || -> () { panic!("a panic in a task") });
    });
    s.define("got", r#"(message! cx (to-string (command-data cx)))"#);
    s.eval("(define (spin) (spin))").unwrap();
    s
}

fn start(s: &mut Server, name: &str, body: &str) {
    now(
        s,
        &format!(r#"(start-task! cx "{name}" "got" (lambda () {body}))"#),
    );
}

/// Runs code as a command's, which has a context.
fn now(s: &mut Server, code: &str) {
    s.command("now", "C-c y", code);
    s.run("C-c y");
}

/// Takes reports until something has been said that holds the text, and returns all
/// that was said by then.
#[track_caller]
fn until(s: &mut Server, text: &str) -> Vec<String> {
    let mut heard = s.heard();
    while !heard.iter().any(|said| said.contains(text)) {
        let report = s.reports.recv_timeout(LIMIT);
        let report = report.unwrap_or_else(|_| panic!("{text:?} is never said: {heard:?}"));
        s.send(report);
        s.settle();
        heard.extend(s.heard());
    }
    heard
}

/// What `(running-tasks)` comes to.
fn running(s: &mut Server) -> String {
    s.heard();
    now(s, "(message! cx (to-string (map cadr (running-tasks))))");
    s.heard().join(" ")
}

/// Waits for every task to end, taking in what is reported.
#[track_caller]
fn all_ended(s: &mut Server) {
    let began = Instant::now();
    while s
        .eval("(unless (null? (running-tasks)) (error \"still running\"))")
        .is_err()
    {
        assert!(began.elapsed() < LIMIT, "a task never ends");
        std::thread::yield_now();
    }
    // The report of the last may have come after that evaluation's.
    s.take_reports();
    s.settle();
}

#[test]
fn a_task_gives_its_command_what_it_comes_to() {
    let mut s = server();
    start(&mut s, "one", r#""done""#);
    until(&mut s, r#"("done")"#);
    start(&mut s, "two", r#"(list "a" "b")"#);
    until(&mut s, r#"("a" "b")"#);
    start(&mut s, "nothing", "void");
    until(&mut s, "()");
    assert_eq!(running(&mut s), "()");
}

#[test]
fn a_task_that_fails_is_said_so_and_its_worker_goes_on() {
    let mut s = server();
    for _ in 0..4 {
        start(&mut s, "bad", "(car 1)");
        until(&mut s, "task bad failed");
    }
    start(&mut s, "number", "7");
    until(&mut s, "returns a string");
    start(&mut s, "good", r#""fine""#);
    until(&mut s, r#"("fine")"#);
}

#[test]
fn a_task_that_never_ends_can_be_cancelled_and_others_run() {
    let mut s = server();
    // More than there are workers, so that one waits.
    for name in ["a", "b", "c", "d"] {
        start(&mut s, name, "(spin)");
    }
    start(&mut s, "last", r#""ran""#);
    assert_eq!(running(&mut s), r#"("a" "b" "c" "d" "last")"#);
    // Commands go on beside them.
    s.run("x");
    assert_eq!(s.text(), "x");
    let began = Instant::now();
    // The waiting one first, then those running.
    now(
        &mut s,
        "(for-each (lambda (n) (cancel-task! cx n)) (list 4 1 2))",
    );
    until(&mut s, r#"("ran")"#);
    assert!(began.elapsed() < LIMIT / 4);
    assert_eq!(running(&mut s), r#"("c")"#);
    s.heard();
    now(
        &mut s,
        r#"(unless (cancel-task! cx 3) (error "it was running"))"#,
    );
    assert_eq!(s.heard(), Vec::<String>::new());
    assert_eq!(running(&mut s), "()");
    // Round and round, the workers replaced each time.
    for round in 0..10 {
        start(&mut s, "loop", "(spin)");
        now(
            &mut s,
            "(for-each (lambda (t) (cancel-task! cx (car t))) (running-tasks))",
        );
        start(&mut s, "after", &format!(r#""round {round}""#));
        until(&mut s, &format!(r#"("round {round}")"#));
    }
}

#[test]
fn cancelling_what_has_ended_does_nothing() {
    let mut s = server();
    start(&mut s, "quick", r#""one""#);
    until(&mut s, r#"("one")"#);
    now(
        &mut s,
        r#"(when (cancel-task! cx 1) (error "it had ended"))"#,
    );
    now(
        &mut s,
        r#"(when (cancel-task! cx 999) (error "there is none"))"#,
    );
    assert_eq!(s.heard(), Vec::<String>::new());
    start(&mut s, "next", r#""two""#);
    until(&mut s, r#"("two")"#);
}

/// Without Vyne's safepoint patch this crashed or hung in 15 runs of 1,010. With it,
/// none of 1,010 did. See `docs/decisions/0011-tasks.md`.
#[test]
fn a_task_whose_thread_dies_is_reported_and_its_worker_replaced() {
    let mut s = server();
    start(&mut s, "doomed", "(panic!)");
    // It is found out when a task is next started.
    let mut heard = Vec::new();
    let began = Instant::now();
    while !heard.iter().any(|said: &String| said.contains("doomed")) {
        assert!(began.elapsed() < LIMIT, "{heard:?}");
        start(&mut s, "probe", "void");
        heard.extend(until(&mut s, "()"));
        s.take_reports();
        s.settle();
        heard.extend(s.heard());
    }
    assert!(
        heard.contains(&"task doomed failed: its thread stopped".to_owned()),
        "{heard:?}"
    );
    for round in 0..6 {
        start(&mut s, "after", &format!(r#""round {round}""#));
        until(&mut s, &format!(r#"("round {round}")"#));
    }
}

#[test]
fn a_result_waits_until_the_user_is_free() {
    let mut s = server();
    s.command("ask", "C-t", r#"(prompt-text! cx "Wait: " "answered" "")"#);
    s.define("answered", r#"(message! cx "answered")"#);
    s.run("C-t");
    // The task is started by the other session's command, for this one's prompt to
    // be in the way of it.
    s.command(
        "go",
        "C-j",
        r#"(start-task! cx "t" "got" (lambda () "held"))"#,
    );
    s.eval(r#"(bind-key-in "minibuffer" "C-j" "go")"#).unwrap();
    s.run("C-j");
    all_ended(&mut s);
    assert_eq!(s.heard(), Vec::<String>::new());
    s.run("RET");
    assert_eq!(s.heard(), ["answered", r#"("held")"#]);
}

#[test]
fn a_tasks_command_shows_without_taking_the_keyboard() {
    let mut s = server();
    s.send(Event::Viewport {
        session: A,
        rows: 20,
    });
    s.define(
        "show",
        r#"(set-buffer-text! cx "*found*" (car (command-data cx)))
           (display-buffer cx "*found*")
           (message! cx "shown")"#,
    );
    now(&mut s, r#"(start-task! cx "find" "show" (lambda () "it"))"#);
    until(&mut s, "shown");
    let state = s.editor.session(A).unwrap();
    let shown = |id| s.editor.buffer(id).unwrap().name().to_owned();
    assert_eq!(shown(state.window().buffer), "*scratch*");
    let mut names: Vec<String> = state.windows().map(|window| shown(window.buffer)).collect();
    names.sort();
    assert_eq!(names, ["*found*", "*scratch*"]);

    // Where there is no other window, it waits to be asked for.
    let mut s = server();
    s.send(Event::Drawing {
        session: A,
        splits: false,
        floats: false,
        tabs: false,
        clipboard: false,
    });
    s.define(
        "show",
        r#"(set-buffer-text! cx "*found*" "it") (display-buffer cx "*found*")"#,
    );
    now(&mut s, r#"(start-task! cx "find" "show" (lambda () "it"))"#);
    until(&mut s, "*found* is ready");
    let window = s.editor.session(A).unwrap().window();
    assert_eq!(s.editor.buffer(window.buffer).unwrap().name(), "*scratch*");
}

#[test]
fn a_tasks_command_cannot_take_the_keyboard() {
    let mut s = server();
    s.define(
        "ask",
        r#"(prompt-text! cx "Now: " "got" "") (split-window! cx "below")"#,
    );
    now(&mut s, r#"(start-task! cx "t" "ask" (lambda () "x"))"#);
    until(&mut s, "a task's command cannot ask");
    let state = s.editor.session(A).unwrap();
    assert!(state.prompt().is_none());
    assert_eq!(state.windows().count(), 1);
}

#[test]
fn a_task_has_no_command_context_and_cannot_start_another() {
    let mut s = server();
    // The context a command had is closed by the time the task could use it.
    s.eval(
        "(define (count n) (if (= n 0) 0 (count (- n 1))))
         (define (spin-a-while) (count 3000000))",
    )
    .unwrap();
    start(&mut s, "t", "(spin-a-while) (buffer-size cx)");
    until(&mut s, "task t failed");
}

#[test]
fn a_session_that_ends_leaves_its_tasks_with_nobody_to_tell() {
    let mut s = server();
    s.eval("(define (count n) (if (= n 0) 0 (count (- n 1))))")
        .unwrap();
    start(&mut s, "t", r#"(count 3000000) "late""#);
    s.heard();
    s.send(Event::SessionEnded { session: A });
    all_ended(&mut s);
    assert_eq!(s.heard(), Vec::<String>::new());
}

/// Tasks keep data that only their own stacks reach, make cyclic garbage and check the
/// data, while commands define and assign globals. `VYNE_SOAK_SECONDS` sets how long
/// it runs, for longer runs by hand.
#[test]
fn tasks_keep_their_data_while_collections_run() {
    let seconds = std::env::var("VYNE_SOAK_SECONDS").ok();
    let seconds = seconds.and_then(|set| set.parse().ok()).unwrap_or(3);
    let mut s = server();
    s.eval(
        r#"(define (churn n)
             (when (> n 0) (let ([b (box n)]) (set-box! b b)) (churn (- n 1))))
           (define (records n)
             (if (= n 0)
                 (list)
                 (cons (list n (box n) (hash 'id n) (lambda () n)) (records (- n 1)))))
           (define (sound? kept n)
             (or (= n 0)
                 (let ([r (car kept)])
                   (and (equal? (car r) n)
                        (equal? (unbox (list-ref r 1)) n)
                        (equal? (hash-try-get (list-ref r 2) 'id) n)
                        (equal? ((list-ref r 3)) n)
                        (sound? (cdr kept) (- n 1))))))
           (define (soak-round)
             (define kept (records 500))
             (churn 5000)
             (if (sound? kept 500) "sound" "damaged"))
           (define tally 0)"#,
    )
    .unwrap();
    let began = Instant::now();
    let mut rounds = 0;
    while began.elapsed().as_secs() < seconds {
        for _ in 0..6 {
            start(&mut s, "soak", "(soak-round)");
        }
        s.eval(&format!(
            "(define (added-{rounds}) {rounds}) (set! tally (+ tally 1)) (churn 5000)"
        ))
        .unwrap();
        all_ended(&mut s);
        rounds += 1;
        let heard = s.heard();
        assert!(
            heard.iter().all(|said| said == r#"("sound")"#),
            "round {rounds}: {heard:?}"
        );
        assert_eq!(heard.len(), 6, "round {rounds}: {heard:?}");
    }
    println!("{rounds} rounds");
}
