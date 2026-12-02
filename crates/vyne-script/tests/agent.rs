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
