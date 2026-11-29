//! The host rules: every job gets one answer, runaway scripts can be stopped, and
//! a panic does not take the thread with it.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use steel_parser::tokens::{IntLiteral, InternedNumber, NumberLiteral, RealLiteral};
use vyne_script::steel::steel_vm::engine::Engine;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;
use vyne_script::{JobError, JobId, ScriptThread};

/// Generous, so that a slow machine fails only when something is stuck.
const LIMIT: Duration = Duration::from_secs(60);

type Answer = Result<Result<String, String>, JobError>;

fn spawn() -> ScriptThread {
    ScriptThread::spawn(Engine::new).unwrap()
}

/// Queues code, to give the last value or the error it ends with.
fn eval(thread: &ScriptThread, code: &str) -> (JobId, mpsc::Receiver<Answer>) {
    let (sender, receiver) = mpsc::channel();
    let code = code.to_owned();
    let id = thread.submit(
        move |engine| {
            engine
                .run(code)
                .map(|values| values.last().map_or_else(String::new, ToString::to_string))
                .map_err(|error| error.to_string())
        },
        move |answer| sender.send(answer).unwrap(),
    );
    (id, receiver)
}

fn answer(receiver: &mpsc::Receiver<Answer>) -> Answer {
    let first = receiver.recv_timeout(LIMIT).expect("the job is answered");
    // The sender is gone with the callback, so there cannot be a second answer.
    assert!(receiver.recv_timeout(LIMIT).is_err(), "answered twice");
    first
}

fn value(thread: &ScriptThread, code: &str) -> String {
    answer(&eval(thread, code).1)
        .expect("the job ran")
        .expect("the code succeeded")
}

/// Waits until a script has called `(started!)`.
fn spawn_reporting() -> (ScriptThread, mpsc::Receiver<()>) {
    let (started, receiver) = mpsc::channel();
    let thread = ScriptThread::spawn(move || {
        let mut engine = Engine::new();
        let started = std::sync::Mutex::new(started.clone());
        engine.register_fn("started!", move || {
            let _ = started.lock().unwrap().send(());
        });
        engine
    })
    .unwrap();
    (thread, receiver)
}

const SPIN: &str = "(define (spin) (spin)) (started!) (spin)";

#[test]
fn definitions_last_from_job_to_job_and_errors_leave_the_engine_usable() {
    let thread = spawn();
    value(&thread, "(define x 41)");
    let failed = answer(&eval(&thread, "(+ x \"one\")").1).unwrap();
    assert!(failed.is_err(), "{failed:?}");
    assert_eq!(value(&thread, "(+ x 1)"), "42");
}

#[test]
fn a_loop_is_interrupted_and_the_engine_keeps_its_definitions() {
    let (thread, started) = spawn_reporting();
    value(&thread, "(define kept 7)");
    for round in 0..20 {
        let (id, receiver) = eval(&thread, SPIN);
        started.recv_timeout(LIMIT).expect("the loop starts");
        thread.interrupt(id);
        // Interrupting twice is harmless.
        thread.interrupt(id);
        assert_eq!(answer(&receiver), Err(JobError::Interrupted), "{round}");
        assert_eq!(value(&thread, "(+ kept 1)"), "8", "{round}");
    }
}

#[test]
fn a_loop_that_catches_errors_is_still_interrupted() {
    let (thread, started) = spawn_reporting();
    let (id, receiver) = eval(
        &thread,
        "(define (stubborn)
           (with-handler (lambda (e) #f) (define (spin) (spin)) (spin))
           (stubborn))
         (started!)
         (stubborn)",
    );
    started.recv_timeout(LIMIT).expect("the loop starts");
    thread.interrupt(id);
    assert_eq!(answer(&receiver), Err(JobError::Interrupted));
    assert_eq!(value(&thread, "(+ 1 2)"), "3");
}

#[test]
fn a_job_interrupted_before_it_starts_never_runs() {
    let (thread, started) = spawn_reporting();
    let ran = Arc::new(AtomicBool::new(false));
    let (spinning, first) = eval(&thread, SPIN);
    started.recv_timeout(LIMIT).expect("the loop starts");
    let (sender, second) = mpsc::channel();
    let flag = Arc::clone(&ran);
    let queued = thread.submit(
        move |_| flag.store(true, Ordering::SeqCst),
        move |answer| sender.send(answer).unwrap(),
    );
    let (_, third) = eval(&thread, "(+ 1 2)");
    thread.interrupt(queued);
    thread.interrupt(spinning);
    assert_eq!(answer(&first), Err(JobError::Interrupted));
    assert_eq!(
        second.recv_timeout(LIMIT).unwrap(),
        Err(JobError::Interrupted)
    );
    assert_eq!(answer(&third), Ok(Ok("3".to_owned())));
    assert!(!ran.load(Ordering::SeqCst));
}

#[test]
fn a_late_interrupt_does_not_reach_a_later_job() {
    let thread = spawn();
    value(
        &thread,
        "(define (count n) (if (= n 0) 'done (count (- n 1))))",
    );
    for _ in 0..200 {
        let (id, receiver) = eval(&thread, "(count 10)");
        answer(&receiver).unwrap().unwrap();
        thread.interrupt(id);
        assert_eq!(value(&thread, "(count 2000)"), "done");
    }
}

#[test]
fn interrupts_racing_the_end_of_jobs_hit_only_their_own() {
    let thread = spawn();
    value(
        &thread,
        "(define (count n) (if (= n 0) 'done (count (- n 1))))",
    );
    let mut interrupted = 0;
    for round in 0..600_u64 {
        let (id, receiver) = eval(&thread, "(count 3000)");
        let (_, next) = eval(&thread, "(count 3000)");
        thread::sleep(Duration::from_micros(round * 7 % 400));
        thread.interrupt(id);
        match answer(&receiver) {
            Err(JobError::Interrupted) => interrupted += 1,
            other => assert_eq!(other, Ok(Ok("done".to_owned()))),
        }
        assert_eq!(answer(&next), Ok(Ok("done".to_owned())), "round {round}");
    }
    // Both outcomes are possible; seeing only one would prove little.
    println!("{interrupted} of 600 jobs interrupted");
}

#[test]
fn an_interrupt_works_while_another_scheme_thread_makes_garbage() {
    let (thread, started) = spawn_reporting();
    value(
        &thread,
        "(define (churn n) (when (> n 0) (let ([b (box n)]) (set-box! b b)) (churn (- n 1))))
         (define stop (box #f))
         (define (background) (churn 10000) (unless (unbox stop) (background)))
         (define worker (spawn-native-thread background))",
    );
    for round in 0..10 {
        let (id, receiver) = eval(
            &thread,
            "(define (busy) (churn 1000) (busy)) (started!) (busy)",
        );
        started.recv_timeout(LIMIT).expect("the loop starts");
        thread::sleep(Duration::from_millis(20));
        thread.interrupt(id);
        assert_eq!(answer(&receiver), Err(JobError::Interrupted), "{round}");
    }
    value(&thread, "(set-box! stop #t) (thread-join! worker)");
}

/// Steel's parser keeps number literals in one table for the whole process, and
/// 0.8.3 made a literal's index visible before its value: another thread parsing
/// the same number panicked.
#[test]
fn threads_that_parse_the_same_new_number_can_all_read_it() {
    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for n in 0..100_000 {
                    // Numbers no other test uses, so that they are new to the table.
                    let literal =
                        NumberLiteral::Real(RealLiteral::Int(IntLiteral::Small(1_000_000_000 + n)));
                    assert_eq!(InternedNumber::from(literal.clone()).resolve(), literal);
                }
            });
        }
    });
}

/// In Steel 0.8.3 an interrupt and a collector's pause use the same two flags, so
/// that either can undo the other and a thread can be left asleep for good. The
/// patched copy keeps them apart; this test and the next hold it to that.
#[test]
fn ending_a_pause_does_not_end_an_interrupt() {
    let mut engine = Engine::new();
    let controller = engine.get_thread_state_controller();
    controller.pause_for_safepoint();
    controller.interrupt();
    // What a collector does when it has finished.
    controller.resume();
    assert!(engine.run("(+ 1 2)").is_err());
    controller.clear_interrupt();
    assert!(engine.run("(+ 1 2)").is_ok());
}

#[test]
fn an_interrupt_does_not_end_a_pause() {
    let (controller_sender, controller_receiver) = mpsc::channel();
    let (sender, receiver) = mpsc::channel();
    let worker = thread::spawn(move || {
        let mut engine = Engine::new();
        let controller = engine.get_thread_state_controller();
        controller.pause_for_safepoint();
        controller.interrupt();
        controller_sender.send(controller).unwrap();
        sender.send(engine.run("(+ 1 2)").is_err()).unwrap();
    });
    let controller = controller_receiver.recv_timeout(LIMIT).unwrap();
    // The collector is still at work, so the interrupted thread has to wait.
    assert!(receiver.recv_timeout(Duration::from_millis(500)).is_err());
    controller.resume();
    worker.thread().unpark();
    assert!(receiver.recv_timeout(LIMIT).expect("the thread goes on"));
    worker.join().unwrap();
}

/// In Steel 0.8.3 the collector writes the flags an interrupt does, and so can
/// overwrite one: in the M0 spike about one single interrupt in twelve was lost
/// this way.
#[test]
fn no_interrupt_is_lost_to_the_collector() {
    let (thread, started) = spawn_reporting();
    value(
        &thread,
        "(define (churn n) (when (> n 0) (let ([b (box n)]) (set-box! b b)) (churn (- n 1))))
         (define (make-live n acc) (if (= n 0) acc (make-live (- n 1) (cons (box n) acc))))
         (define live (make-live 10000 '()))
         (define (busy) (churn 1000) (busy))",
    );
    for round in 0..150_u64 {
        let (id, receiver) = eval(&thread, "(started!) (busy)");
        started.recv_timeout(LIMIT).expect("the loop starts");
        thread::sleep(Duration::from_millis(1 + round * 7 % 23));
        thread.interrupt(id);
        assert_eq!(answer(&receiver), Err(JobError::Interrupted), "{round}");
    }
}

#[test]
fn other_scheme_threads_go_on_while_this_one_waits_for_work() {
    static ROUNDS: AtomicUsize = AtomicUsize::new(0);
    static STOP: AtomicBool = AtomicBool::new(false);
    let thread = ScriptThread::spawn(|| {
        let mut engine = Engine::new();
        engine.register_fn("round-done!", || {
            ROUNDS.fetch_add(1, Ordering::SeqCst);
        });
        engine.register_fn("stop?", || STOP.load(Ordering::SeqCst));
        engine
    })
    .unwrap();
    value(
        &thread,
        "(define (churn n) (when (> n 0) (let ([b (box n)]) (set-box! b b)) (churn (- n 1))))
         (define (background) (churn 10000) (round-done!) (unless (stop?) (background)))
         (define worker (spawn-native-thread background))",
    );
    // No jobs now. Enough rounds that the others had to collect many times.
    let target = ROUNDS.load(Ordering::SeqCst) + 500;
    let start = std::time::Instant::now();
    while ROUNDS.load(Ordering::SeqCst) < target {
        assert!(
            start.elapsed() < LIMIT,
            "stalled after {} rounds",
            ROUNDS.load(Ordering::SeqCst)
        );
        thread::sleep(Duration::from_millis(10));
    }
    STOP.store(true, Ordering::SeqCst);
    value(&thread, "(thread-join! worker)");
}

#[test]
fn a_panic_replaces_the_engine_and_runs_the_setup_again() {
    let setups = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&setups);
    let thread = ScriptThread::spawn(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        let mut engine = Engine::new();
        engine.run("(define from-setup 5)").unwrap();
        engine
    })
    .unwrap();
    value(&thread, "(define lost 1)");
    let (sender, receiver) = mpsc::channel::<Result<(), JobError>>();
    thread.submit(
        |_| panic!("a helper went wrong"),
        move |answer| sender.send(answer).unwrap(),
    );
    assert_eq!(
        receiver.recv_timeout(LIMIT).unwrap(),
        Err(JobError::Panicked)
    );
    assert_eq!(value(&thread, "from-setup"), "5");
    assert!(answer(&eval(&thread, "lost").1).unwrap().is_err());
    assert_eq!(setups.load(Ordering::SeqCst), 2);
    // The new engine can be interrupted too.
    let (id, receiver) = eval(&thread, "(define (spin) (spin)) (spin)");
    thread::sleep(Duration::from_millis(50));
    thread.interrupt(id);
    assert_eq!(answer(&receiver), Err(JobError::Interrupted));
}

#[test]
fn dropping_the_thread_answers_every_job() {
    let (thread, started) = spawn_reporting();
    let (_, first) = eval(&thread, SPIN);
    started.recv_timeout(LIMIT).expect("the loop starts");
    let (_, second) = eval(&thread, "(+ 1 2)");
    drop(thread);
    assert_eq!(answer(&first), Err(JobError::Interrupted));
    assert_eq!(answer(&second), Err(JobError::Stopped));
}

#[test]
fn a_setup_that_fails_answers_jobs_as_stopped() {
    let thread = ScriptThread::spawn(|| panic!("no engine")).unwrap();
    let (_, receiver) = eval(&thread, "(+ 1 2)");
    assert_eq!(answer(&receiver), Err(JobError::Stopped));
    let (_, after) = eval(&thread, "(+ 1 2)");
    assert_eq!(answer(&after), Err(JobError::Stopped));
}

/// Without Vyne's safepoint patch, a panic in a native function on a second Scheme
/// thread, while this one assigns globals, crashed, hung or broke the engine in 15 runs
/// of 1,276. With it, none of 1,276 did. One run proves little: see
/// `docs/decisions/0011-tasks.md`.
#[test]
fn a_panic_on_a_second_thread_leaves_the_engine_working() {
    let thread = ScriptThread::spawn(|| {
        let mut engine = Engine::new();
        engine.register_fn("panic!", || -> () { panic!("a panic on a second thread") });
        engine
    })
    .unwrap();
    value(
        &thread,
        "(define (churn n) (when (> n 0) (let ([b (box n)]) (set-box! b b)) (churn (- n 1))))
         (define stop (box #f))
         (define (background) (churn 10000) (unless (unbox stop) (background)))
         (define worker (spawn-native-thread background))",
    );
    value(
        &thread,
        "(define table (hash))
         (define (assign n)
           (when (> n 0) (set! table (hash-insert table n (list n))) (assign (- n 1))))",
    );
    for _ in 0..5 {
        value(
            &thread,
            "(define doomed (spawn-native-thread (lambda () (panic!))))",
        );
        value(&thread, "(assign 200) (churn 20000)");
    }
    value(&thread, "(set-box! stop #t) (thread-join! worker)");
}
