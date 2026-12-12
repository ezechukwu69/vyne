//! Programs run with their output in a buffer.

use crate::common;

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use common::{Directory, LIMIT, TestClient};
use rustix::process::{Pid, test_kill_process};
use vyne_protocol::Request;
use vyne_server::Options;

#[test]
fn a_flood_of_output_leaves_the_editor_answering_and_dies_with_its_children() {
    let d = Directory::new();
    let notes = d.file("notes", "");
    fs::create_dir(d.0.join("src")).unwrap();
    d.file("src/a.rs", "one\ntwo\nthree\n");
    d.file(
        "flood.sh",
        "echo $$ > pids\nsleep 100 &\necho $! >> pids\n\
         printf '\\033[31msrc/a.rs:3:1: bad\\033[0m\\n'\nsleep 1\nexec yes line\n",
    );
    let directory = d.0.display().to_string();
    let scheme = format!(
        "(define-command \"flood\" \"processes\" \"Flood.\" \"M-x f l o o d RET\"
           (lambda (cx) (run-compilation! cx \"sh flood.sh\" \"{directory}\")))
         (bind-key \"C-c z f\" \"flood\")"
    );
    let server = common::isolated(Options {
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    a.show(&notes);

    a.run("C-c z f");
    a.run("C-x b * c o m p i l a t i o n * RET");
    a.until(|client| client.text().contains("bad"));
    let red = |face: &str| face == "terminal-red";
    assert!(a.window().font_lock.iter().any(|one| red(&one.face)));

    // The place is shown as one to click.
    let shown = |face: &str| face == "compile-place";
    assert!(a.window().font_lock.iter().any(|one| shown(&one.face)));
    let bad = a.window().lines.iter().position(|l| l.text.contains("bad"));
    let line = a.window().first_line + bad.unwrap() as u64;

    // The first error is gone to, from the output into another window.
    a.run("M-g e");
    a.until(|client| client.window().name == "a.rs");
    assert_eq!(a.window().cursor.line, 2);

    // So is one clicked.
    a.run("C-x b * c o m p i l a t i o n * RET");
    a.send(Request::Lens {
        window: a.window().id,
        line,
    });
    a.until(|client| client.window().name == "a.rs");
    assert_eq!(a.window().cursor.line, 2);

    // Typing goes on while the output pours in.
    a.run("C-x b n o t e s RET");
    thread::sleep(Duration::from_secs(2));
    let started = Instant::now();
    for _ in 0..40 {
        a.run("x");
    }
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert!(a.text().contains(&"x".repeat(40)));

    a.run("M-x k i l l - c o m p i l a t i o n RET");
    a.hear("Compilation ended by signal");
    let pids = fs::read_to_string(d.0.join("pids")).unwrap();
    let pids = pids.lines().map(|line| line.parse().unwrap());
    let pids: Vec<Pid> = pids.map(|pid| Pid::from_raw(pid).unwrap()).collect();
    assert_eq!(pids.len(), 2);
    let deadline = Instant::now() + LIMIT;
    while pids.iter().any(|&pid| test_kill_process(pid).is_ok()) {
        assert!(Instant::now() < deadline, "something it started lives on");
        thread::sleep(Duration::from_millis(20));
    }

    // Asked for in the output, a command runs where the last one did.
    a.run("C-x b * c o m p i l a t i o n * RET");
    a.run("C-x p c");
    a.run(&"DEL ".repeat("sh flood.sh".len()));
    a.run("p w d RET");
    let header = format!("In {directory}\n$ pwd\n");
    let directory_kept = |client: &TestClient| client.text().starts_with(&header);
    a.until(directory_kept);
}

#[test]
fn errors_are_found_in_the_directories_make_went_into() {
    let d = Directory::new();
    fs::create_dir_all(d.0.join("lib/inner")).unwrap();
    d.file("lib/a.c", "one\ntwo\n");
    d.file("lib/inner/b.c", "one\ntwo\nthree\n");
    d.file("c.c", "one\n");
    let lib = d.0.join("lib").display().to_string();
    d.file(
        "make.sh",
        &format!(
            "echo \"make[1]: Entering directory '{lib}'\"\n\
             echo \"make[2]: Entering directory 'inner'\"\n\
             echo 'b.c:3:1: error: deep'\n\
             echo \"make[2]: Leaving directory 'inner'\"\n\
             echo 'a.c:2: error: shallow'\n\
             echo \"make[1]: Leaving directory '{lib}'\"\n\
             echo 'c.c:1: error: top'\n"
        ),
    );
    let directory = d.0.display().to_string();
    let scheme = format!(
        "(define-command \"build\" \"processes\" \"Build.\" \"M-x b u i l d RET\"
           (lambda (cx) (run-compilation! cx \"sh make.sh\" \"{directory}\")))
         (bind-key \"C-c z b\" \"build\")"
    );
    let server = common::isolated(Options {
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    a.show(&d.file("notes", ""));
    a.run("C-c z b");
    a.hear("Compilation finished");
    a.run("M-g e");
    let at = |name: &'static str, line: u64| {
        move |client: &TestClient| {
            client.window().name == name && client.window().cursor.line == line
        }
    };
    a.until(at("b.c", 2));
    a.run("M-g e");
    a.until(at("a.c", 1));
    a.run("M-g e");
    a.until(at("c.c", 0));
    server.stop().unwrap();
}

#[test]
fn a_second_compilation_runs_beside_the_first_and_one_can_be_typed_to() {
    let d = Directory::new();
    let directory = d.0.display().to_string();
    let scheme = format!(
        "(define-command \"second\" \"processes\" \"Second.\" \"M-x s e c o n d RET\"
           (lambda (cx) (run-compilation! cx \"echo second\" \"{directory}\")))
         (bind-key \"C-c z s\" \"second\")"
    );
    let server = common::isolated(Options {
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    a.show(&d.file("notes", ""));

    // Started to read what is typed, sed waits for it.
    a.run("C-u C-x p c");
    a.run(&"DEL ".repeat("make -k".len()));
    a.run("s e d SPC s / a / b / RET");
    a.until(|client| client.text().contains("$ sed s/a/b/"));

    // Another runs in a buffer of its own meanwhile.
    a.run("C-x b n o t e s RET");
    a.run("C-c z s");
    a.hear("*2 compilation*: Compilation finished");
    a.run("C-x b * 2 SPC c o m p i l a t i o n * RET");
    a.until(|client| client.text().contains("\nsecond\n"));

    a.run("C-x b * c o m p i l a t i o n * RET");
    a.run("i");
    a.run("c a t RET");
    a.until(|client| client.text().contains("\ncat\n"));
    // A pipe's output waits until its input has ended.
    a.run("C-c C-d");
    a.hear("Compilation finished");
    a.until(|client| client.text().contains("\ncbt\n"));
    server.stop().unwrap();
}

#[test]
fn a_script_hears_of_output_as_it_comes_and_can_signal_the_process() {
    let scheme = r#"(define-command "stream" "processes" "Stream." "M-x s t r e a m RET"
          (lambda (cx)
            (define data (command-data cx))
            (cond
              [(null? data)
               (start-process! cx "*stream*" (list "sh" "-c" "echo up; exec sleep 100")
                               "/" "stream" #t)]
              [(equal? (car data) "output") (message! cx "heard output")]
              [else
               (message! cx (string-append "heard " (list-ref data 2) " "
                                           (list-ref data 3)))])))
        (define-command "interrupt" "processes" "Interrupt." "M-x i n t e r r u p t RET"
          (lambda (cx) (signal-process! cx "*stream*" "INT")))
        (bind-key "C-c z s" "stream")
        (bind-key "C-c z i" "interrupt")"#;
    let server = common::isolated(Options {
        scheme: Some(scheme.to_owned()),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    a.run("C-c z s");
    a.hear("heard output");
    a.run("C-c z i");
    a.hear("heard signalled 2");
}

#[test]
fn the_process_monitor_asks_a_process_to_end_and_forces_it_when_told() {
    let d = Directory::new();
    // One that does not end when asked.
    d.file(
        "stubborn.sh",
        "trap '' TERM\necho $$ > pid\necho up\nwhile :; do sleep 1; done\n",
    );
    let directory = d.0.display().to_string();
    // `t-ask` asks as RET on the row of this test's own process does.
    let scheme = format!(
        r#"
(define-command "t-start" "processes" "Start." "M-x t - s t a r t RET"
  (lambda (cx)
    (if (null? (command-data cx))
        (start-process! cx "*stubborn*" (list "sh" "stubborn.sh") "{directory}" "t-start" #t)
        (message! cx "heard output"))))
(define-command "t-ask" "processes" "Ask." "M-x t - a s k RET"
  (lambda (cx)
    (define row (car (filter (lambda (cells) (string-contains? (to-string cells) "stubborn.sh"))
                             (process-sample))))
    (ui-update! cx %monitor-surface (lambda (state) (hash-insert state 'pending (car row))))
    (prompt! cx "Stop it? " "process-monitor-stopped" (list "Yes, ask it to end" "No"))))
(bind-key "C-c z s" "t-start")
(bind-key "C-c z m" "process-monitor")
(bind-key "C-c z a" "t-ask")
(bind-key "C-c z f" "process-monitor-force")
"#
    );
    let server = common::isolated(Options {
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    a.run("C-c z s");
    a.hear("heard output");
    let pid = fs::read_to_string(d.0.join("pid")).unwrap();
    let process = Pid::from_raw(pid.trim().parse().unwrap()).unwrap();
    let asked = |a: &mut TestClient| {
        a.until(|client| {
            let view = client.view.as_ref();
            view.is_some_and(|view| view.prompt.is_some())
        });
    };

    a.run("C-c z m");
    a.run("C-c z a");
    asked(&mut a);
    a.run("C-n RET");
    a.run("C-c z a");
    asked(&mut a);
    a.run("RET");
    a.hear(&format!("Asked process {} to end", pid.trim()));
    assert!(test_kill_process(process).is_ok(), "it ignores being asked");
    // Forcing is refused until the process has had a few seconds to end.
    thread::sleep(Duration::from_secs(4));

    a.run("C-c z f");
    asked(&mut a);
    a.run("RET");
    a.hear(&format!("Forced process {} to end", pid.trim()));
    let until = Instant::now() + LIMIT;
    while test_kill_process(process).is_ok() {
        assert!(Instant::now() < until, "it is still there");
        thread::sleep(Duration::from_millis(20));
    }
    server.stop().unwrap();
}
