//! The agent panel (M41) against the fake agent of vyne-acp: a v1 agent proposes a write,
//! the panel shows it, and the keys decide it hunk by hunk. Needs
//! `cargo build -p vyne-acp --bin fake-acp-agent` first; without it the test says so and ends.

mod common;

use common::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn fake() -> Option<PathBuf> {
    let found = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/fake-acp-agent");
    found.exists().then_some(found)
}

/// Runs the code again until it does not fail, or says why it still does.
fn eventually(s: &mut Server, code: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match s.eval(code) {
            Ok(()) => return,
            Err(why) if Instant::now() > end => panic!("{code}: {why}"),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[test]
fn a_write_the_agent_proposes_is_decided_hunk_by_hunk_from_the_panel() {
    let Some(program) = fake() else {
        eprintln!("fake-acp-agent is not built: cargo build -p vyne-acp --bin fake-acp-agent");
        return;
    };
    let dir = std::env::temp_dir().join(format!("vyne-agent-panel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let mut s = Server::new();
    s.eval(&format!(
        r#"(acp-define-agent! "fake" "{}" (list "1") #t)
           (define sid (acp-start! "fake" "{}"))
           (acp-prompt! sid "write {}" (list))"#,
        program.display(),
        dir.display(),
        file.display()
    ))
    .unwrap();
    // It is listed, with the version it settled on.
    s.eval(r#"(unless (equal? (list-ref (car (acp-sessions)) 2) "1") (error "version"))"#)
        .unwrap();
    eventually(
        &mut s,
        r#"(unless (= 2 (length (filter (lambda (r) (equal? (car r) "hunk")) (acp-snapshot sid))))
             (error "no hunks yet"))"#,
    );
    // Nothing is written yet.
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\nb\nc\nd\ne\n");
    s.command("t-open", "C-c 1", r#"(%agent-open! cx sid)"#);
    s.run("C-c 1");
    assert!(s.editor.surfaces().by_name("*agent*").is_some());
    // y accepts the first hunk, n rejects the second.
    s.run("M-x a g e n t - y e s RET");
    s.run("M-x a g e n t - n o RET");
    eventually(
        &mut s,
        r#"(let ([w (acp-take-writes! sid)])
             (unless (and (= 1 (length w)) (equal? (list-ref (car w) 2) "A\nb\nc\nd\ne\n"))
               (error "the write is not what was accepted" w)))"#,
    );
    s.eval("(acp-stop! sid)").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

fn start(s: &mut Server, program: &std::path::Path, dir: &std::path::Path, file: &std::path::Path) {
    s.eval(&format!(
        r#"(acp-define-agent! "fake" "{}" (list "1") #t)
           (define sid (acp-start! "fake" "{}"))
           (acp-prompt! sid "write {}" (list))"#,
        program.display(),
        dir.display(),
        file.display()
    ))
    .unwrap();
    eventually(
        s,
        r#"(unless (= 2 (length (filter (lambda (r) (equal? (car r) "hunk")) (acp-snapshot sid))))
             (error "no hunks yet"))"#,
    );
    s.command("t-open", "C-c 1", "(%agent-open! cx sid)");
    s.command("t-sync", "C-c 2", r#"(%agent-sync! cx (ui-state "*agent*"))"#);
    s.run("C-c 1");
}

#[test]
fn an_accepted_write_reaches_a_file_no_buffer_holds_and_the_agent_is_told() {
    let Some(program) = fake() else { return };
    let dir = std::env::temp_dir().join(format!("vyne-agent-disk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let mut s = Server::new();
    start(&mut s, &program, &dir, &file);
    // The bare keys of the panel decide the hunks.
    s.run("y");
    s.run("n");
    let end = Instant::now() + Duration::from_secs(20);
    while std::fs::read_to_string(&file).unwrap() != "A\nb\nc\nd\ne\n" {
        assert!(Instant::now() < end, "the file was not written");
        s.take_reports();
        s.run("C-c 2");
        std::thread::sleep(Duration::from_millis(50));
    }
    eventually(
        &mut s,
        r#"(unless (equal? (list-ref (list-ref (acp-snapshot sid) 0) 3) "idle") (error "not done"))"#,
    );
    s.eval("(acp-stop! sid)").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_accepted_write_goes_into_the_open_buffer_unsaved() {
    let Some(program) = fake() else { return };
    let dir = std::env::temp_dir().join(format!("vyne-agent-buffer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let mut s = Server::new();
    s.open(A, file.to_str().unwrap(), "a\nb\nc\nd\ne\n");
    start(&mut s, &program, &dir, &file);
    s.run("A");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        s.run("C-c 2");
        std::thread::sleep(Duration::from_millis(50));
        // The file's buffer, not the panel.
        if held(&s, &file).as_deref() == Some("A\nb\nc\nd\nE\n") {
            break;
        }
        assert!(Instant::now() < end, "the buffer did not change");
    }
    // Nothing was saved. (The change is the agent's own, so the user's `undo` leaves it:
    // a command to undo an agent's turn is not built.)
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\nb\nc\nd\ne\n");
    s.eval(r#"(acp-stop! sid)"#).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

fn held(s: &Server, file: &std::path::Path) -> Option<String> {
    s.editor
        .buffers()
        .find(|(_, b)| b.path() == Some(file))
        .map(|(_, b)| b.buffer().text().to_string())
}
