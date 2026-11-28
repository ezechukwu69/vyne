//! Experiments for PLAN.md section 1.5. Each runs in its own process:
//! `cargo run --release -- <experiment>`. A hang is a result, so every
//! experiment that can hang runs under a deadline.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use steel::SteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

// ---- Question 1: is `Engine` `Send`? A compile-time assertion. -------------
#[cfg(any(feature = "sync", feature = "assert-send"))]
const _: () = {
    const fn assert_send<T: Send>() {}
    const fn assert_sync<T: Sync>() {}
    assert_send::<Engine>();
    assert_sync::<Engine>();
};

static PANICKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn exit_checked() -> ! {
    if PANICKED.load(Ordering::SeqCst) {
        println!("  INVALID: a thread panicked during this experiment");
        std::process::exit(101);
    }
    std::process::exit(0);
}

// ---- Counts stop-the-world mark-and-sweep collections via Steel's log. -----
static COLLECTIONS: AtomicUsize = AtomicUsize::new(0);
/// Collection attempts, including those that only sweep unreferenced slots.
static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);

struct GcCounter;

impl log::Log for GcCounter {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target() == "gc"
    }
    fn log(&self, record: &log::Record) {
        if record.target() != "gc" {
            return;
        }
        match record.args().to_string().as_str() {
            "Marking the heap" => COLLECTIONS.fetch_add(1, Ordering::Relaxed),
            "SteelVal gc invocation" => ATTEMPTS.fetch_add(1, Ordering::Relaxed),
            _ => 0,
        };
    }
    fn flush(&self) {}
}

fn collections() -> usize {
    COLLECTIONS.load(Ordering::Relaxed)
}

fn run(engine: &mut Engine, code: impl Into<String>) -> Vec<SteelVal> {
    let code: String = code.into();
    engine
        .run(code.clone())
        .unwrap_or_else(|e| panic!("scheme error in {code}: {e}"))
}

fn show(engine: &mut Engine, code: &str) -> String {
    match engine.run(code.to_owned()) {
        Ok(values) => values.last().map_or("<none>".into(), |v| v.to_string()),
        Err(e) => format!("error: {}", e.to_string().lines().next().unwrap_or("")),
    }
}

/// Runs `f` on a new thread. `None` means it did not finish before the deadline.
fn deadline<T: Send + 'static>(
    limit: Duration,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(limit).ok()
}

/// Allocates heap boxes that only a mark-and-sweep can reclaim (self cycles).
const CHURN: &str = r#"
(define (churn n)
  (when (> n 0)
    (let ([b (box n)])
      (set-box! b b))
    (churn (- n 1))))
"#;

const WORKLOAD_LIVE: &str = r#"
(define (make-live n acc)
  (if (= n 0) acc (make-live (- n 1) (cons (box n) acc))))
"#;

const WORKLOAD: &str = r#"
(define (command n)
  (when (> n 0)
    (let ([b (box n)])
      (set-box! b b)
      (insert-char! n))
    (command (- n 1))))
(define (command-acyclic n)
  (when (> n 0)
    (let ([b (box n)])
      (insert-char! (unbox b)))
    (command-acyclic (- n 1))))
(define (background-loop)
  (churn 10000)
  (if (stop-requested?) 'stopped (background-loop)))
"#;

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx]
}

fn summary(label: &str, mut samples: Vec<Duration>, gcs: usize) {
    samples.sort_unstable();
    let over = samples
        .iter()
        .filter(|d| **d > Duration::from_millis(16))
        .count();
    println!(
        "{label:<34} n={:<6} p50={:>10.1?} p99={:>10.1?} p99.9={:>10.1?} max={:>10.1?} >16ms={over:<5} gcs={gcs}",
        samples.len(),
        percentile(&samples, 0.50),
        percentile(&samples, 0.99),
        percentile(&samples, 0.999),
        samples[samples.len() - 1],
    );
}

// ---- Question 2: what does cloning an engine share? ------------------------
fn clone_bindings() {
    let mut a = Engine::new();
    run(
        &mut a,
        "(define existing 1) (define shared-box (box 'original))",
    );
    let mut b = a.clone();

    run(&mut b, "(define only-in-b 2)");
    println!(
        "define in B, read in A      : {}",
        show(&mut a, "only-in-b")
    );
    run(&mut b, "(set! existing 99)");
    println!("set! in B, A sees           : {}", show(&mut a, "existing"));
    run(&mut b, "(set-box! shared-box 'changed-by-b)");
    println!(
        "set-box! in B, A sees       : {}",
        show(&mut a, "(unbox shared-box)")
    );
}

/// Last in its process: calling a name registered only in the sibling.
fn clone_native() {
    let mut a = Engine::new();
    let mut b = a.clone();
    a.register_fn("only-a-native", || 7isize);
    println!("native registered in A, in B: calling it ...");
    println!(
        "native registered in A, in B: {}",
        show(&mut b, "(only-a-native)")
    );
}

/// The clone shares the heap but gets its own thread synchronizer. If a
/// collection triggered by B does not see values rooted only in A, A's values
/// are freed and their slots reused.
fn clone_heap() {
    let mut a = Engine::new();
    let mut b = a.clone();
    run(
        &mut a,
        "(define (build n acc) (if (= n 0) acc (build (- n 1) (cons (box n) acc))))
         (define a-only (build 2000 '()))
         (define (check xs n bad)
           (if (null? xs) bad
               (check (cdr xs) (+ n 1)
                      (if (equal? (unbox (car xs)) n) bad (+ bad 1)))))",
    );
    println!(
        "A corrupt boxes before B GC : {} of 2000",
        show(&mut a, "(check a-only 1 0)")
    );
    let before = collections();
    run(&mut b, CHURN);
    run(&mut b, "(churn 2000000)");
    println!("collections run by B        : {}", collections() - before);
    println!(
        "A corrupt boxes after B GC  : {} of 2000",
        show(&mut a, "(check a-only 1 0)")
    );
}

fn engine_cost() {
    for i in 0..3 {
        let start = Instant::now();
        let engine = Engine::new();
        println!("Engine::new() #{i}            : {:?}", start.elapsed());
        let start = Instant::now();
        let _clone = engine.clone();
        println!("Engine::clone() #{i}          : {:?}", start.elapsed());
    }
}

// ---- Question 3: do blocking natives stall collection on other threads? ----
fn native_stall(kind: &str) {
    let blocker = match kind {
        "none" => "(lambda () 'done)",
        "registered" => "(lambda () (blocking-native 2000))",
        "builtin-sleep" => "(lambda () (time/sleep-ms 2000))",
        "channel-recv" => "(lambda () (channel/recv (channels-receiver idle)))",
        "scheme-loop" => "(lambda () (define (spin) (spin)) (spin))",
        other => panic!("unknown kind {other}"),
    };
    let result = deadline(Duration::from_secs(10), move || {
        let mut engine = Engine::new();
        engine.register_fn("blocking-native", |ms: usize| {
            thread::sleep(Duration::from_millis(ms as u64));
        });
        run(&mut engine, CHURN);
        run(&mut engine, "(define idle (channels/new))");
        run(
            &mut engine,
            format!("(define background (spawn-native-thread {blocker}))"),
        );
        thread::sleep(Duration::from_millis(100));
        let before = collections();
        let mut chunks = Vec::new();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1500) {
            let t = Instant::now();
            run(&mut engine, "(churn 5000)");
            chunks.push(t.elapsed());
        }
        let t = Instant::now();
        run(&mut engine, "(define fresh-global 1)");
        let define = t.elapsed();
        (chunks, define, collections() - before)
    });
    match result {
        Some((chunks, define, gcs)) => {
            summary(&format!("allocate beside {kind}"), chunks, gcs);
            println!("  define while background blocked : {define:?}");
        }
        None => println!("allocate beside {kind:<18} STALLED (no result after 10 s)"),
    }
}

/// The interactive engine waits for work, as it would between key presses,
/// while a background Scheme thread allocates.
fn idle_main(use_safepoint: bool) {
    let mut engine = Engine::new();
    engine.register_fn("report", {
        let count = &*Box::leak(Box::new(AtomicUsize::new(0)));
        move || {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    run(&mut engine, CHURN);
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let done_tx = std::sync::Mutex::new(done_tx);
    engine.register_fn("signal-done", move || {
        let _ = done_tx.lock().unwrap().send(());
    });
    let before = collections();
    run(
        &mut engine,
        "(define background (spawn-native-thread (lambda () (churn 2000000) (signal-done))))",
    );
    let start = Instant::now();
    let wait = || done_rx.recv_timeout(Duration::from_secs(10)).is_ok();
    let finished = if use_safepoint {
        engine.enter_safepoint(wait)
    } else {
        wait()
    };
    println!(
        "idle main, enter_safepoint={use_safepoint:<5} : background {} after {:?}, gcs={}",
        if finished { "finished" } else { "STALLED" },
        start.elapsed(),
        collections() - before
    );
    // The background thread may still be spinning on the idle engine.
    std::process::exit(0);
}

#[cfg(not(feature = "sync"))]
fn moved_engine(_moved: bool) {
    println!("moved-engine                : not possible, Engine is not Send without sync");
}

#[cfg(feature = "sync")]
/// The same workload on an engine used by its creating thread (`moved = false`)
/// or by a different one.
fn moved_engine(moved: bool) {
    fn workload(engine: &mut Engine) -> usize {
        let before = collections();
        run(
            engine,
            "(define t (spawn-native-thread (lambda () (churn 1000000))))",
        );
        for _ in 0..200 {
            run(engine, "(churn 5000)");
        }
        run(engine, "(thread-join! t)");
        collections() - before
    }
    let label = if moved {
        "engine moved across threads"
    } else {
        "engine on creating thread  "
    };
    let (tx, rx) = mpsc::channel();
    let report = move |gcs: usize| {
        let _ = tx.send(gcs);
    };
    // The watchdog is the thread that does not own the work.
    let watchdog = move || match rx.recv_timeout(Duration::from_secs(20)) {
        Ok(gcs) => println!("{label} : completed, gcs={gcs}"),
        Err(e) => println!("{label} : no result ({e}) within 20 s"),
    };
    if moved {
        let mut engine = Engine::new();
        run(&mut engine, CHURN);
        thread::spawn(move || report(workload(&mut engine)));
        watchdog();
    } else {
        let watcher = thread::spawn(move || {
            watchdog();
            std::process::exit(0);
        });
        let mut engine = Engine::new();
        run(&mut engine, CHURN);
        report(workload(&mut engine));
        watcher.join().unwrap();
    }
    std::process::exit(0);
}

/// Two Scheme threads of one engine allocating beside a live heap. No Rust
/// natives and no `call_function`, so a failure here is not the harness's.
fn shared_alloc(live: usize) {
    let mut engine = Engine::new();
    run(&mut engine, CHURN);
    run(&mut engine, WORKLOAD_LIVE);
    run(
        &mut engine,
        format!("(define live-data (make-live {live} '()))"),
    );
    run(
        &mut engine,
        "(define t (spawn-native-thread (lambda () (churn 2000000))))",
    );
    for _ in 0..400 {
        run(&mut engine, "(churn 5000)");
    }
    run(&mut engine, "(thread-join! t)");
    println!("shared-alloc live={live}: completed, gcs={}", collections());
    exit_checked();
}

/// Calls a command that allocates 200 boxes until the heap has been collected
/// often enough to show the pattern. `cyclic` garbage needs a mark-and-sweep;
/// `acyclic` garbage does not.
fn gc_pause(live: usize, garbage: &str) {
    let command = match garbage {
        "cyclic" => "command",
        "acyclic" => "command-acyclic",
        other => panic!("unknown garbage {other}"),
    };
    let mut engine = workload_engine(live);
    let attempts_before = ATTEMPTS.load(Ordering::Relaxed);
    let marks_before = collections();
    let mut all = Vec::new();
    let mut marking = Vec::new();
    let start = Instant::now();
    while all.len() < 1_000_000 && marking.len() < 40 && start.elapsed() < Duration::from_secs(90) {
        let before = collections();
        let t = Instant::now();
        engine
            .call_function_by_name_with_args(command, vec![SteelVal::IntV(200)])
            .expect("command failed");
        let took = t.elapsed();
        if collections() > before {
            marking.push(took);
        }
        all.push(took);
    }
    let label = format!("{garbage} live={live}");
    summary(&label, all, collections() - marks_before);
    println!(
        "  collection attempts={} ; calls that marked, in order: {:.0?}",
        ATTEMPTS.load(Ordering::Relaxed) - attempts_before,
        marking
    );
    exit_checked();
}

/// Interrupts an allocating loop, either once or repeatedly until it stops.
/// The engine's own collector writes the same flag an interrupt does.
fn interrupt_race(resend: bool) {
    const TRIALS: u64 = 20;
    let (controller_tx, controller_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    thread::spawn(move || {
        let mut engine = workload_engine(10_000);
        run(&mut engine, "(define (spin) (churn 1000) (spin))");
        let controller = engine.get_thread_state_controller();
        controller_tx.send(controller.clone()).unwrap();
        while go_rx.recv().is_ok() {
            let result = engine.run("(spin)");
            controller.resume();
            done_tx.send(result.is_err()).unwrap();
        }
    });
    let controller = controller_rx.recv().expect("engine thread failed");
    let mut lost = 0;
    let mut latencies = Vec::new();
    for trial in 0..TRIALS {
        go_tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(100 + (trial * 37) % 230));
        let sent = Instant::now();
        controller.interrupt();
        let mut waited_once = false;
        loop {
            let wait = Duration::from_millis(if resend { 20 } else { 5_000 });
            match done_rx.recv_timeout(wait) {
                Ok(_) => break,
                Err(_) => {
                    if !resend && !waited_once {
                        lost += 1;
                        waited_once = true;
                    }
                    controller.interrupt();
                    assert!(
                        sent.elapsed() < Duration::from_secs(60),
                        "cannot stop the loop"
                    );
                }
            }
        }
        if !waited_once {
            latencies.push(sent.elapsed());
        }
    }
    println!(
        "interrupt resend={resend:<5} : {lost} of {TRIALS} single interrupts lost (still running after 5 s)"
    );
    if !latencies.is_empty() {
        summary("  time to stop", latencies, collections());
    }
    exit_checked();
}

fn spawn_from_scheme() {
    let mut engine = Engine::new();
    println!(
        "(spawn-native-thread ...)   : {}",
        show(&mut engine, "(spawn-native-thread (lambda () 1))")
    );
}

/// Option B under load: separate engines allocating at once while each checks
/// that its own live data is intact.
fn isolated_stress(seconds: u64) {
    let workers: Vec<_> = (0..4)
        .map(|_| {
            thread::spawn(move || {
                let mut engine = workload_engine(100_000);
                run(
                    &mut engine,
                    "(define (check xs n bad)
                       (if (null? xs) bad
                           (check (cdr xs) (+ n 1)
                                  (if (equal? (unbox (car xs)) n) bad (+ bad 1)))))",
                );
                let start = Instant::now();
                let mut rounds = 0;
                while start.elapsed() < Duration::from_secs(seconds) {
                    run(&mut engine, "(churn 100000)");
                    let bad = show(&mut engine, "(check live-data 1 0)");
                    assert_eq!(bad, "0", "live data corrupted");
                    rounds += 1;
                }
                rounds
            })
        })
        .collect();
    let rounds: Vec<usize> = workers
        .into_iter()
        .map(|w| w.join().expect("worker failed"))
        .collect();
    println!(
        "isolated-stress {seconds} s, 4 engines: rounds={rounds:?} gcs={} corrupt=0 panics=0",
        collections()
    );
}

// ---- Question 4: how long are pauses with a realistic heap? ----------------
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn workload_engine(live: usize) -> Engine {
    let mut engine = Engine::new();
    engine.register_fn("insert-char!", |n: isize| n);
    engine.register_fn("stop-requested?", || STOP.load(Ordering::Relaxed));
    run(&mut engine, CHURN);
    run(&mut engine, WORKLOAD_LIVE);
    run(&mut engine, WORKLOAD);
    run(
        &mut engine,
        format!("(define live-data (make-live {live} '()))"),
    );
    engine
}

/// Times a key-bound command called from Rust. Each call allocates `allocs`
/// short-lived cyclic boxes and calls a Rust primitive for each.
fn time_commands(engine: &mut Engine, label: &str, calls: usize, allocs: isize) {
    let before = collections();
    let mut samples = Vec::with_capacity(calls);
    for _ in 0..calls {
        let t = Instant::now();
        engine
            .call_function_by_name_with_args("command", vec![SteelVal::IntV(allocs)])
            .expect("command failed");
        samples.push(t.elapsed());
    }
    summary(label, samples, collections() - before);
}

fn pauses(mode: &str, live: usize) {
    const CALLS: usize = 20_000;
    const ALLOCS: isize = 20;
    let mut engine = workload_engine(live);
    let label = format!("{mode} live={live}");
    match mode {
        "alone" => time_commands(&mut engine, &label, CALLS, ALLOCS),
        // Option A: the background loop is a Scheme thread of the same engine.
        "shared" => {
            run(
                &mut engine,
                "(define bg (spawn-native-thread background-loop))",
            );
            thread::sleep(Duration::from_millis(100));
            time_commands(&mut engine, &label, CALLS, ALLOCS);
            STOP.store(true, Ordering::Relaxed);
        }
        // Option B: a second engine on its own thread, with its own heap.
        "isolated" => {
            let (ready_tx, ready_rx) = mpsc::channel();
            let background = thread::spawn(move || {
                let mut other = workload_engine(live);
                ready_tx.send(()).unwrap();
                while !STOP.load(Ordering::Relaxed) {
                    run(&mut other, "(churn 10000)");
                }
            });
            ready_rx.recv().unwrap();
            time_commands(&mut engine, &label, CALLS, ALLOCS);
            STOP.store(true, Ordering::Relaxed);
            background.join().unwrap();
        }
        "define" => {
            run(
                &mut engine,
                "(define bg (spawn-native-thread background-loop))",
            );
            thread::sleep(Duration::from_millis(100));
            let before = collections();
            let samples = (0..2_000)
                .map(|i| {
                    let t = Instant::now();
                    run(&mut engine, format!("(define g{i} {i})"));
                    t.elapsed()
                })
                .collect();
            summary(
                &format!("shared define live={live}"),
                samples,
                collections() - before,
            );
            STOP.store(true, Ordering::Relaxed);
        }
        other => panic!("unknown mode {other}"),
    }
    exit_checked();
}

// ---- The shared engine: definitions common to every thread. ----------------
/// A background Scheme thread that runs the closures sent to it, which is how
/// Vyne would hand it work. The host must not clone the engine to reach it.
const BACKGROUND_WORKER: &str = r#"
(define jobs (channels/new))
(define replies (channels/new))
(define (worker)
  (let ([job (channel/recv (channels-receiver jobs))])
    (channel/send (channels-sender replies) (job))
    (worker)))
(define background (spawn-native-thread worker))
(define (in-background thunk)
  (channel/send (channels-sender jobs) thunk)
  (channel/recv (channels-receiver replies)))
"#;

fn shared_definitions() {
    let result = deadline(Duration::from_secs(30), || {
        let mut engine = Engine::new();
        run(&mut engine, BACKGROUND_WORKER);
        let mut check = |label: &str, setup: &str, read: &str, expected: &str| {
            let setup = show(&mut engine, setup);
            let got = show(&mut engine, read);
            let verdict = if got == expected { "ok  " } else { "FAIL" };
            println!("  {verdict} {label:<52} got {got}");
            if setup.starts_with("error") {
                println!("       setup {setup}");
            }
        };
        check(
            "defined after the thread started, read there",
            "(define late 'from-interactive)",
            "(in-background (lambda () late))",
            "from-interactive",
        );
        check(
            "defined by the background thread, read here",
            "(in-background (lambda () (eval '(define made-there 'from-background))))",
            "made-there",
            "from-background",
        );
        check(
            "set! here, read there",
            "(define counter 1) (set! counter 2)",
            "(in-background (lambda () counter))",
            "2",
        );
        check(
            "set! there, read here",
            "(in-background (lambda () (set! counter 3)))",
            "counter",
            "3",
        );
        check(
            "box changed there, read here",
            "(define cell (box 'old)) (in-background (lambda () (set-box! cell 'new)))",
            "(unbox cell)",
            "new",
        );
        run(
            &mut engine,
            "(define (greet) 'first) (define (hook) (greet))",
        );
        let mut check = |label: &str, setup: &str, read: &str, expected: &str| {
            let setup = show(&mut engine, setup);
            let got = show(&mut engine, read);
            let verdict = if got == expected { "ok  " } else { "FAIL" };
            println!("  {verdict} {label:<52} got {got}");
            if setup.starts_with("error") {
                println!("       setup {setup}");
            }
        };
        check(
            "redefined function, new lookup there",
            "(define (greet) 'second)",
            "(in-background (lambda () (greet)))",
            "second",
        );
        check(
            "redefined function, caller defined earlier, here",
            "1",
            "(hook)",
            "second",
        );
        check(
            "redefined function, caller defined earlier, there",
            "1",
            "(in-background hook)",
            "second",
        );
        check(
            "set! of a function, caller defined earlier, there",
            "(define (greet2) 'first) (define (hook2) (greet2)) (set! greet2 (lambda () 'second))",
            "(in-background hook2)",
            "second",
        );
    });
    if result.is_none() {
        println!("  FAIL no result within 30 s");
    }
    exit_checked();
}

/// Latency of an interactive command while a background Scheme thread of the
/// same engine allocates, until the shared heap has been marked often enough.
fn shared_pauses(live: usize, garbage: &str) {
    let (command, background) = match garbage {
        "cyclic" => ("command", "background-loop"),
        "acyclic" => ("command-acyclic", "background-acyclic"),
        other => panic!("unknown garbage {other}"),
    };
    let mut engine = workload_engine(live);
    run(
        &mut engine,
        "(define (background-acyclic)
           (command-acyclic 10000)
           (if (stop-requested?) 'stopped (background-acyclic)))",
    );
    run(
        &mut engine,
        format!("(define bg (spawn-native-thread {background}))"),
    );
    thread::sleep(Duration::from_millis(100));
    let before = collections();
    let mut samples = Vec::new();
    let start = Instant::now();
    while samples.len() < 2_000_000
        && collections() - before < 12
        && start.elapsed() < Duration::from_secs(45)
    {
        let t = Instant::now();
        engine
            .call_function_by_name_with_args(command, vec![SteelVal::IntV(20)])
            .expect("command failed");
        samples.push(t.elapsed());
    }
    let gcs = collections() - before;
    STOP.store(true, Ordering::Relaxed);
    summary(&format!("bg {garbage} live={live}"), samples, gcs);
    println!("  ran for {:.1?}", start.elapsed());
    exit_checked();
}

/// Which kind of value the soak found damaged, by `check-field` number.
const FIELDS: [&str; 7] = [
    "record list",
    "struct",
    "list inside a struct",
    "mutable vector",
    "hash map",
    "box",
    "closure",
];

/// Several Scheme threads of one engine keep data that is reachable only from
/// their own stacks, allocate cyclic garbage, and verify the data, while the
/// interactive thread redefines globals.
const SOAK: &str = r#"
(struct item (id tags))
(define (make-record i)
  (list (item i (list "tag" i))
        (mutable-vector i (+ i 1))
        (hash 'id i)
        (box i)
        (let ([k i]) (lambda () k))))
(define (check-field n ok) (if ok #t (begin (bad-field! n) #f)))
(define (record-ok? r i)
  (and (check-field 0 (and (list? r) (= (length r) 5)))
       (let ([s (list-ref r 0)]
             [v (list-ref r 1)]
             [h (list-ref r 2)]
             [b (list-ref r 3)]
             [f (list-ref r 4)])
         ;; Check types first: an error would try to print the damaged value.
         (and (check-field 1 (and (item? s) (equal? (item-id s) i)))
              (check-field 2 (equal? (list-ref (item-tags s) 1) i))
              (check-field 3 (and (mutable-vector? v) (equal? (vector-ref v 1) (+ i 1))))
              (check-field 4 (and (hash? h) (equal? (hash-try-get h 'id) i)))
              (check-field 5 (equal? (unbox b) i))
              (check-field 6 (and (function? f) (equal? (f) i)))))))
(define (records n acc)
  (if (= n 0) acc (records (- n 1) (cons (make-record n) acc))))
(define (count-bad rs i bad)
  (if (null? rs)
      bad
      (count-bad (cdr rs) (+ i 1) (if (record-ok? (car rs) i) bad (+ bad 1)))))
(define (vector-churn n)
  (when (> n 0)
    (let ([v (mutable-vector n n)])
      (vector-set! v 0 v))
    (vector-churn (- n 1))))
(define (soak-round mine)
  (churn 20000)
  (vector-churn 5000)
  (let ([bad (count-bad mine 1 0)])
    (when (> bad 0) (corrupt! bad)))
  (tick!))
(define (soak-loop mine)
  (soak-round mine)
  (if (stop-requested?) 'done (soak-loop mine)))
(define (soak-worker) (soak-loop (records 2000 '())))
"#;

static ROUNDS: AtomicUsize = AtomicUsize::new(0);
static THREADS: AtomicUsize = AtomicUsize::new(0);
static REDEFINING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The first damaged value ends the run: the data cannot be trusted after it.
fn report_damage(field: usize) {
    println!(
        "shared-soak with {} background threads, redefining={}: CORRUPT {} after {} rounds, {} collections",
        THREADS.load(Ordering::Relaxed),
        REDEFINING.load(Ordering::Relaxed),
        FIELDS[field],
        ROUNDS.load(Ordering::Relaxed),
        collections()
    );
    std::process::exit(1);
}

fn shared_soak(seconds: u64, threads: usize, redefine: bool) {
    static CORRUPT: AtomicUsize = AtomicUsize::new(0);
    let mut engine = Engine::new();
    engine.register_fn("stop-requested?", || STOP.load(Ordering::Relaxed));
    engine.register_fn("corrupt!", |n: usize| {
        CORRUPT.fetch_add(n, Ordering::Relaxed);
    });
    engine.register_fn("bad-field!", report_damage);
    THREADS.store(threads, Ordering::Relaxed);
    REDEFINING.store(redefine, Ordering::Relaxed);
    engine.register_fn("tick!", || {
        ROUNDS.fetch_add(1, Ordering::Relaxed);
    });
    run(&mut engine, CHURN);
    run(&mut engine, SOAK);
    run(&mut engine, "(define global-records (records 2000 '()))");
    for i in 0..threads {
        run(
            &mut engine,
            format!("(define t{i} (spawn-native-thread soak-worker))"),
        );
    }
    let start = Instant::now();
    let mut mine = 0;
    while start.elapsed() < Duration::from_secs(seconds) {
        if redefine {
            run(
                &mut engine,
                format!("(define redefined (list {mine} (box {mine})))"),
            );
        }
        run(&mut engine, "(soak-round global-records)");
        mine += 1;
        assert!(!PANICKED.load(Ordering::SeqCst), "a thread panicked");
    }
    STOP.store(true, Ordering::Relaxed);
    for i in 0..threads {
        run(&mut engine, format!("(thread-join! t{i})"));
    }
    println!(
        "shared-soak {seconds} s with {threads} background threads, redefining={redefine}: rounds={} (interactive {mine}) gcs={} corrupt={} panics=0",
        ROUNDS.load(Ordering::Relaxed),
        collections(),
        CORRUPT.load(Ordering::Relaxed)
    );
    exit_checked();
}

/// Can a runaway job on a background Scheme thread be stopped from Scheme?
fn interrupt_background() {
    let result = deadline(Duration::from_secs(10), || {
        let mut engine = Engine::new();
        run(
            &mut engine,
            "(define (spin) (spin))
             (define t (spawn-native-thread spin))
             (time/sleep-ms 200)",
        );
        let start = Instant::now();
        run(&mut engine, "(thread-interrupt t)");
        let joined = show(&mut engine, "(thread-join! t)");
        let took = start.elapsed();
        let after = show(&mut engine, "(+ 1 2)");
        println!(
            "background thread, (thread-interrupt t): joined after {took:?} => {joined}; (+ 1 2) =>  {after}"
        );
    });
    if result.is_none() {
        println!("background thread, (thread-interrupt t): NOT INTERRUPTED within 10 s");
    }
    exit_checked();
}

/// What it costs to keep every shadowed definition, which the second patch does.
fn redefine_cost(count: usize) {
    let mut engine = Engine::new();
    let start = Instant::now();
    for i in 0..count {
        run(&mut engine, format!("(define (f) {i})"));
    }
    println!(
        "{count} redefinitions of one function: {:.1?}",
        start.elapsed()
    );
}

/// Does a type error about an awkward value, raised on a Scheme thread, leave the
/// process running? Steel prints the value into the error message.
fn error_display(kind: &str) {
    let value = match kind {
        "long" => {
            "(define (build n acc) (if (= n 0) acc (build (- n 1) (cons n acc))))
             (define v (build 100000 '()))"
        }
        "nested" => {
            "(define (nest n acc) (if (= n 0) acc (nest (- n 1) (list acc))))
             (define v (nest 100000 '()))"
        }
        "cyclic" => "(define v (box 0)) (set-box! v (list v v))",
        other => panic!("unknown kind {other}"),
    };
    let mut engine = Engine::new();
    run(&mut engine, value);
    run(
        &mut engine,
        "(define t (spawn-native-thread (lambda () (+ 1 v))))",
    );
    let outcome = show(&mut engine, "(thread-join! t)");
    println!(
        "type error on a background thread, {kind} value: process survived => {:.70}",
        outcome
    );
    exit_checked();
}

/// Rust keeps Scheme closures, as keymaps and hooks would, while collections run
/// beside a background Scheme thread. Each closure owns a mutated variable and a box.
fn host_held(mode: &str) {
    let mut engine = workload_engine(10_000);
    run(
        &mut engine,
        "(define (make-hook i)
           (let ([count i] [cell (box i)])
             (lambda (expected)
               (set! count (+ count 1))
               (and (equal? count expected) (equal? (unbox cell) i)))))",
    );
    let hooks: Vec<SteelVal> = (0..200)
        .map(|i| {
            engine
                .call_function_by_name_with_args("make-hook", vec![SteelVal::IntV(i)])
                .expect("making a hook")
        })
        .collect();
    let roots: Vec<_> = match mode {
        "bare" => Vec::new(),
        "rooted" => hooks.iter().map(SteelVal::as_rooted).collect(),
        other => panic!("unknown mode {other}"),
    };
    run(
        &mut engine,
        "(define bg (spawn-native-thread background-loop))",
    );
    let before = collections();
    let start = Instant::now();
    let mut calls = 0;
    let mut damaged = 0;
    while damaged == 0 && collections() - before < 40 && start.elapsed() < Duration::from_secs(60) {
        calls += 1;
        for (i, hook) in (0..).zip(&hooks) {
            let expected = SteelVal::IntV(i + calls);
            let result = engine.call_function_with_args(hook.clone(), vec![expected]);
            if !matches!(result, Ok(SteelVal::BoolV(true))) {
                damaged += 1;
            }
        }
        engine
            .call_function_by_name_with_args("command", vec![SteelVal::IntV(200)])
            .expect("command failed");
    }
    STOP.store(true, Ordering::Relaxed);
    println!(
        "closures held by Rust, {mode:<6}: rounds={calls} collections={} damaged={damaged} of {}",
        collections() - before,
        hooks.len()
    );
    drop(roots);
    exit_checked();
}

// ---- Question 5: can a runaway script be interrupted? ----------------------
/// Runs `code` and interrupts it from another thread after 200 ms, resending
/// every `resend` if given.
fn interrupt_case(label: &str, code: &str, background_gc: bool) {
    let (controller_tx, controller_rx) = mpsc::channel();
    let (tx, rx) = mpsc::channel();
    let code = code.to_owned();
    let label_owned = label.to_owned();
    thread::spawn(move || {
        let mut engine = Engine::new();
        engine.register_fn("blocking-native", |ms: usize| {
            thread::sleep(Duration::from_millis(ms as u64));
        });
        run(&mut engine, CHURN);
        if background_gc {
            run(
                &mut engine,
                "(define (background-loop) (churn 10000) (background-loop))
                 (define bg (spawn-native-thread background-loop))",
            );
        }
        let controller = engine.get_thread_state_controller();
        let sent = Instant::now() + Duration::from_millis(200);
        controller_tx.send(controller.clone()).unwrap();
        let result = engine.run(code);
        let latency = sent.elapsed();
        controller.resume();
        let after = if background_gc {
            "not checked".to_owned()
        } else {
            show(&mut engine, "(+ 1 2)")
        };
        let outcome = match result {
            Ok(_) => "returned normally".to_owned(),
            Err(e) => format!("error: {}", e.to_string().lines().next().unwrap_or("")),
        };
        println!(
            "{label_owned:<30} stopped {latency:?} after interrupt; {outcome}; (+ 1 2) after resume => {after}"
        );
        let _ = tx.send(());
    });
    let controller = controller_rx.recv().expect("engine thread failed");
    thread::sleep(Duration::from_millis(200));
    controller.interrupt();
    if rx.recv_timeout(Duration::from_secs(8)).is_err() {
        println!("{label:<30} NOT INTERRUPTED within 8 s");
    }
    exit_checked();
}

fn interrupt(case: &str) {
    match case {
        "loop" => interrupt_case("tail loop", "(define (spin) (spin)) (spin)", false),
        "alloc" => interrupt_case(
            "allocating loop",
            "(define (spin) (churn 1000) (spin)) (spin)",
            false,
        ),
        "handler" => interrupt_case(
            "loop that catches errors",
            "(define (inner) (inner))
             (define (spin) (with-handler (lambda (e) (spin)) (inner)))
             (spin)",
            false,
        ),
        "native" => interrupt_case("inside 3 s native", "(blocking-native 3000) (+ 1 1)", false),
        "gc" => interrupt_case(
            "tail loop beside GC thread",
            "(define (spin) (spin)) (spin)",
            true,
        ),
        other => panic!("unknown case {other}"),
    }
}

/// `Engine::with_interrupted` accepts a flag. Does setting it stop a script?
fn interrupt_flag() {
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let result = deadline(Duration::from_secs(3), move || {
        let mut engine = Engine::new();
        engine.with_interrupted(flag);
        engine.run("(define (spin) (spin)) (spin)").is_err()
    });
    println!(
        "with_interrupted(true)         : {}",
        match result {
            Some(true) => "script stopped",
            Some(false) => "script returned",
            None => "ignored (still running after 3 s)",
        }
    );
    std::process::exit(0);
}

fn main() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANICKED.store(true, Ordering::SeqCst);
        default_hook(info);
    }));
    log::set_logger(&GcCounter).unwrap();
    log::set_max_level(log::LevelFilter::Debug);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["send"] if cfg!(feature = "sync") => {
            println!("Engine: Send + Sync         : holds (this binary compiled)")
        }
        ["send"] => println!("Engine: Send + Sync         : not asserted without sync"),
        ["clone-bindings"] => clone_bindings(),
        ["clone-native"] => clone_native(),
        ["clone-heap"] => clone_heap(),
        ["shared-alloc", live] => shared_alloc(live.parse().expect("live must be a number")),
        ["gc-pause", live, garbage] => {
            gc_pause(live.parse().expect("live must be a number"), garbage)
        }
        ["interrupt-race", mode] => interrupt_race(*mode == "resend"),
        ["spawn"] => spawn_from_scheme(),
        ["isolated-stress", secs] => isolated_stress(secs.parse().expect("seconds")),
        ["engine-cost"] => engine_cost(),
        ["native-stall", kind] => {
            native_stall(kind);
            std::process::exit(0);
        }
        ["idle-main", safepoint] => idle_main(*safepoint == "safepoint"),
        ["moved-engine", moved] => moved_engine(*moved == "moved"),
        ["pauses", mode, live] => pauses(mode, live.parse().expect("live must be a number")),
        ["shared-definitions"] => shared_definitions(),
        ["shared-pauses", live, garbage] => {
            shared_pauses(live.parse().expect("live must be a number"), garbage)
        }
        ["shared-soak", secs, threads, mode] => shared_soak(
            secs.parse().expect("seconds"),
            threads.parse().expect("threads"),
            *mode == "redefine",
        ),
        ["interrupt-background"] => interrupt_background(),
        ["host-held", mode] => host_held(mode),
        ["redefine-cost", count] => redefine_cost(count.parse().expect("count")),
        ["error-display", kind] => error_display(kind),
        ["interrupt", case] => interrupt(case),
        ["interrupt-flag"] => interrupt_flag(),
        _ => {
            eprintln!("unknown experiment; see run.sh");
            std::process::exit(2);
        }
    }
}
