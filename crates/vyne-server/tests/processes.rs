//! Programs run with their output in a buffer.

mod common;

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use common::{Directory, LIMIT, TestClient};
use rustix::process::{Pid, test_kill_process};
use vyne_protocol::Request;
use vyne_server::{Options, Server};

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
    let server = Server::start(Options {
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
    let server = Server::start(Options {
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
