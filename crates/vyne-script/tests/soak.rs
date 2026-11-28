//! A heap soak for the collector bugs of decision 0001: several Scheme threads of
//! one engine keep data that only their own stacks reach, make cyclic garbage and
//! check the data, while the interactive thread redefines globals.
//!
//! `VYNE_SOAK_SECONDS` sets how long it runs, for longer runs by hand.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use vyne_script::ScriptThread;
use vyne_script::steel::steel_vm::engine::Engine;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;

const THREADS: usize = 3;

static ROUNDS: AtomicUsize = AtomicUsize::new(0);
static DAMAGED: AtomicUsize = AtomicUsize::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static COLLECTIONS: AtomicUsize = AtomicUsize::new(0);

/// Counts collections of the whole heap, which Steel only reports in its log.
struct CountCollections;

impl log::Log for CountCollections {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target() == "gc"
    }

    fn log(&self, record: &log::Record) {
        if record.target() == "gc" && record.args().to_string() == "Marking the heap" {
            COLLECTIONS.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn flush(&self) {}
}

const SOAK: &str = r#"
(define (churn n)
  (when (> n 0)
    (let ([b (box n)])
      (set-box! b b))
    (churn (- n 1))))
(struct item (id tags))
(define (make-record i)
  (list (item i (list "tag" i))
        (mutable-vector i (+ i 1))
        (hash 'id i)
        (box i)
        (let ([k i]) (lambda () k))))
(define (check ok) (if ok #t (begin (damaged!) #f)))
(define (record-ok? r i)
  (and (check (and (list? r) (= (length r) 5)))
       (let ([s (list-ref r 0)]
             [v (list-ref r 1)]
             [h (list-ref r 2)]
             [b (list-ref r 3)]
             [f (list-ref r 4)])
         ;; Types first: an error would try to print the damaged value.
         (and (check (and (item? s) (equal? (item-id s) i)))
              (check (equal? (list-ref (item-tags s) 1) i))
              (check (and (mutable-vector? v) (equal? (vector-ref v 1) (+ i 1))))
              (check (and (hash? h) (equal? (hash-try-get h 'id) i)))
              (check (equal? (unbox b) i))
              (check (and (function? f) (equal? (f) i)))))))
(define (records n acc)
  (if (= n 0) acc (records (- n 1) (cons (make-record n) acc))))
(define (check-all rs i)
  (unless (null? rs)
    (record-ok? (car rs) i)
    (check-all (cdr rs) (+ i 1))))
(define (vector-churn n)
  (when (> n 0)
    (let ([v (mutable-vector n n)])
      (vector-set! v 0 v))
    (vector-churn (- n 1))))
(define (soak-round mine)
  (churn 20000)
  (vector-churn 5000)
  (check-all mine 1)
  (round-done!))
(define (soak-loop mine)
  (soak-round mine)
  (unless (stop?) (soak-loop mine)))
(define (soak-worker) (soak-loop (records 2000 '())))
(define global-records (records 2000 '()))
"#;

fn run(thread: &ScriptThread, code: String) {
    let (sender, receiver) = mpsc::channel();
    thread.submit(
        move |engine| {
            engine
                .run(code)
                .map(|_| ())
                .map_err(|error| error.to_string())
        },
        move |answer| sender.send(answer).unwrap(),
    );
    receiver
        .recv_timeout(Duration::from_secs(120))
        .expect("a round ends")
        .expect("the engine survives")
        .expect("the code succeeds");
}

#[test]
fn values_survive_collections_across_scheme_threads() {
    let seconds = std::env::var("VYNE_SOAK_SECONDS")
        .ok()
        .map_or(10, |value| value.parse().expect("a number of seconds"));
    log::set_logger(&CountCollections).expect("the only logger");
    log::set_max_level(log::LevelFilter::Debug);
    let thread = ScriptThread::spawn(|| {
        let mut engine = Engine::new();
        engine.register_fn("stop?", || STOP.load(Ordering::SeqCst));
        engine.register_fn("damaged!", || {
            DAMAGED.fetch_add(1, Ordering::SeqCst);
        });
        engine.register_fn("round-done!", || {
            ROUNDS.fetch_add(1, Ordering::SeqCst);
        });
        engine
    })
    .unwrap();
    run(&thread, SOAK.to_owned());
    for worker in 0..THREADS {
        run(
            &thread,
            format!("(define worker{worker} (spawn-native-thread soak-worker))"),
        );
    }
    let start = Instant::now();
    let mut mine = 0;
    while start.elapsed() < Duration::from_secs(seconds) && DAMAGED.load(Ordering::SeqCst) == 0 {
        run(
            &thread,
            format!("(define redefined (list {mine} (box {mine})))"),
        );
        run(&thread, "(soak-round global-records)".to_owned());
        mine += 1;
        // Idle now and then, as between key presses: the others must go on.
        if mine % 8 == 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    STOP.store(true, Ordering::SeqCst);
    for worker in 0..THREADS {
        run(&thread, format!("(thread-join! worker{worker})"));
    }
    let total = ROUNDS.load(Ordering::SeqCst);
    let collections = COLLECTIONS.load(Ordering::SeqCst);
    println!("{total} rounds, {mine} of them interactive, {collections} collections");
    assert_eq!(DAMAGED.load(Ordering::SeqCst), 0, "values were damaged");
    assert!(mine > 0 && total > mine, "the other threads ran");
    assert!(
        collections > 0,
        "nothing was collected, so nothing was tested"
    );
}
