//! The agent panel (M41) against the fake agent of vyne-acp: a v1 agent proposes a write,
//! the panel shows it, and the keys decide it hunk by hunk. Needs
//! `cargo build -p vyne-acp --bin fake-acp-agent` first; without it the test says so and ends.

use crate::common;

use common::*;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The terminals queued for agents are the process's: tests that queue or start them take
/// turns, or one starts (and so takes) the terminal another queued.
static TERMINALS: Mutex<()> = Mutex::new(());

fn terminals_turn() -> std::sync::MutexGuard<'static, ()> {
    TERMINALS.lock().unwrap_or_else(PoisonError::into_inner)
}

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
    // Sessions are shared by the tests of this file, so this one is found by its number.
    s.eval(r#"(unless (equal? (list-ref (car (filter (lambda (r) (equal? (car r) (number->string sid))) (acp-sessions))) 2) "1") (error "version"))"#)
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
    s.command(
        "t-sync",
        "C-c 2",
        r#"(%agent-sync! cx (ui-state "*agent*"))"#,
    );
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

/// Runs the panel's tick until the condition holds.
fn until(s: &mut Server, what: &str, mut done: impl FnMut(&Server) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(s) {
        assert!(Instant::now() < end, "{what}");
        s.take_reports();
        s.run("C-c 2");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn an_agents_turn_is_undone_as_one_in_every_buffer_and_the_users_changes_stay() {
    let Some(program) = fake() else { return };
    let dir = std::env::temp_dir().join(format!("vyne-agent-undo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let mut s = Server::new();
    s.open(A, file.to_str().unwrap(), "a\nb\nc\nd\ne\n");
    start(&mut s, &program, &dir, &file);
    s.run("A");
    until(&mut s, "not written", |s| {
        held(s, &file).as_deref() == Some("A\nb\nc\nd\nE\n")
    });
    // The user types below what the agent wrote, then takes the turn back.
    s.command(
        "t-file",
        "C-c 3",
        &format!(r#"(open-file! cx "{}")"#, file.display()),
    );
    s.run("C-c 3");
    s.run("M->");
    s.enter(A, "mine");
    s.run("C-c 1");
    // The message field has the keyboard, so a bare u would be typed: the chord undoes.
    s.run("C-c a u");
    until(&mut s, "not undone", |s| {
        held(s, &file).as_deref() == Some("a\nb\nc\nd\ne\nmine")
    });
    s.eval("(acp-stop! sid)").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_a_v2_agent_changes_itself_is_reloaded_or_asked_about() {
    let Some(program) = fake() else { return };
    let dir = std::env::temp_dir().join(format!("vyne-agent-reload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "old\n").unwrap();
    let mut s = Server::new();
    s.open(A, file.to_str().unwrap(), "old\n");
    s.eval(&format!(
        r#"(acp-define-agent! "fake2" "{}" (list "2") #t)
           (define sid (acp-start! "fake2" "{}"))
           (acp-prompt! sid "wrote {}" (list))"#,
        program.display(),
        dir.display(),
        file.display()
    ))
    .unwrap();
    s.command("t-open", "C-c 1", "(%agent-open! cx sid)");
    s.command(
        "t-file",
        "C-c 3",
        &format!(r#"(open-file! cx "{}")"#, file.display()),
    );
    s.command(
        "t-sync",
        "C-c 2",
        r#"(%agent-tick cx (ui-state "*agent*"))"#,
    );
    s.run("C-c 1");
    reload(&mut s, &file);
    assert_eq!(held(&s, &file).as_deref(), Some("changed by the agent\n"));
    // With unsaved changes nothing is read until the user says so.
    s.run("C-c 3");
    s.enter(A, "mine ");
    s.run("C-c 1");
    s.eval(&format!(
        r#"(acp-prompt! sid "wrote {}" (list))"#,
        file.display()
    ))
    .unwrap();
    // A second report of the same tool call lists nothing, so the card is asked for here.
    s.command(
        "t-stale",
        "C-c 4",
        &format!(r#"(%agent-reload! cx sid (list "{}"))"#, file.display()),
    );
    s.run("C-c 4");
    s.eval(r#"(unless (= 1 (length (%agent-stale-of sid))) (error "not asked"))"#)
        .unwrap();
    assert_eq!(
        held(&s, &file).as_deref(),
        Some("mine changed by the agent\n")
    );
    // The card's Reload button reads the file.
    s.command(
        "t-yes",
        "C-c 5",
        &format!(
            r#"(%agent-act cx (ui-state "*agent*") "reload:{}")"#,
            file.display()
        ),
    );
    s.run("C-c 5");
    reload(&mut s, &file);
    assert_eq!(held(&s, &file).as_deref(), Some("changed by the agent\n"));
    s.eval("(acp-stop! sid)").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Ticks the panel until the editor asks to read the file again, and answers it.
fn reload(s: &mut Server, file: &std::path::Path) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let asked = s.asked.iter().rev().find_map(|effect| match effect {
            vyne_core::Effect::ReadFile { request, .. } => Some(*request),
            _ => None,
        });
        if let Some(request) = asked {
            s.asked.clear();
            let disk = std::fs::read_to_string(file).unwrap();
            s.send(loaded(request, file.to_str().unwrap(), &disk, None));
            return;
        }
        assert!(Instant::now() < end, "the file was not read again");
        s.take_reports();
        s.run("C-c 2");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_panel_folds_a_step_pauses_after_it_and_keeps_what_is_mentioned() {
    let Some(program) = fake() else { return };
    let dir = std::env::temp_dir().join(format!("vyne-agent-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let mut s = Server::new();
    start(&mut s, &program, &dir, &file);
    // A mention is kept in the panel's state, and a click on its chip takes it away.
    s.command(
        "t-mention",
        "C-c 3",
        r#"(%agent-add-mention! cx (list "file" "w.txt" "w.txt"))"#,
    );
    s.run("C-c 3");
    s.eval(
        r#"(unless (= 1 (length (hash-ref (ui-state "*agent*") 'mentions))) (error "no mention"))"#,
    )
    .unwrap();
    s.command(
        "t-unmention",
        "C-c 4",
        r#"(ui-set-state! cx "*agent*" (%agent-act cx (ui-state "*agent*") "unmention:0"))"#,
    );
    s.run("C-c 4");
    s.eval(
        r#"(unless (null? (hash-ref (ui-state "*agent*") 'mentions)) (error "still mentioned"))"#,
    )
    .unwrap();
    // `f` folds every step, again unfolds; the pause asks for a plan first.
    s.run("f");
    s.eval(r#"(%agent-toggle-pause (ui-state "*agent*"))"#)
        .unwrap();
    s.eval(r#"(unless (equal? (%agent-toggle (list "a") "a") (list)) (error "toggle"))"#)
        .unwrap();
    s.eval(r#"(unless (equal? (%agent-without (list 1 2 3) 1) (list 1 3)) (error "without"))"#)
        .unwrap();
    s.eval("(acp-stop! sid)").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_agent_launched_for_a_terminal_is_queued_with_the_board_variable() {
    let _turn = terminals_turn();
    let mut s = Server::new();
    s.eval(
        r#"(define tab (agent-terminal-launch! "Launch test" "claude" (list "--x") "/tmp"))
           (define mine (filter (lambda (r) (equal? (car r) tab)) (agent-terminal-take!)))
           (unless (and (= 1 (length mine))
                        (equal? (list-tail (car mine) 2)
                                (list "env" (string-append "VYNE_BOARD_TERMINAL=" tab) "claude" "--x")))
             (error "not queued as an env command" mine))
           (unless (member (list tab "running" "") (agent-terminals)) (error "not known"))
           (agent-terminal-ended! tab #f)
           (unless (member (list tab "exited" "") (agent-terminals)) (error "not ended"))"#,
    )
    .unwrap();
    // A relative folder is refused.
    assert!(
        s.eval(r#"(agent-terminal-launch! "x" "claude" (list) "rel")"#)
            .is_err()
    );
}

#[test]
fn choosing_an_agent_for_a_terminal_queues_it_in_the_project() {
    let _turn = terminals_turn();
    let mut s = Server::new();
    s.run("C-c a t");
    s.run("C l a u d e SPC C o d e RET");
    s.settle();
    // The prompt's answer reached the command: the terminal was asked for, and started.
    let heard = s.heard();
    assert!(
        heard
            .iter()
            .any(|said| said.contains("Started Claude Code in *Claude Code")),
        "{heard:?}"
    );
}

#[test]
fn the_picker_tells_which_programs_are_installed() {
    let mut s = Server::new();
    s.eval(r#"(unless (program-on-path? "sh") (error "sh is on the PATH"))"#)
        .unwrap();
    s.eval(r#"(when (program-on-path? "no-such-agent-program") (error "found"))"#)
        .unwrap();
    // One row for every agent of the panel and every terminal agent, each saying if it is found:
    // the four the panel starts with and the eight of terminals, and those other tests define.
    s.eval(r#"(unless (>= (length (%agent-choices)) 12) (error "choices"))"#)
        .unwrap();
}

#[test]
fn a_worktree_made_for_an_agent_that_did_not_start_is_taken_away() {
    let dir = std::env::temp_dir().join(format!("vyne-agent-wt-{}", std::process::id()));
    let made = PathBuf::from(format!("{}-wt/agent-try", dir.display()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(made.parent().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let git = |arguments: &[&str]| {
        let done = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(arguments)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {arguments:?}");
        String::from_utf8_lossy(&done.stdout).into_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    let mut s = Server::new();
    // An agent whose program ends at once, so it never starts.
    s.eval(r#"(acp-define-agent! "broken" "/usr/bin/false" (list) #f)"#)
        .unwrap();
    s.command(
        "t-begin",
        "C-c 1",
        &format!(
            r#"(ui-open! cx "agent-picker" %agent-picker)
               (ui-set-state! cx %agent-picker
                 (%agent-begin! cx (hash 'agents (filter (lambda (c) (equal? (list-ref c 5) "broken")) (%agent-choices))
                                         'agent 0 'project "{}" 'prompt "" 'note ""
                                         'worktree #t 'branch "agent/try")))"#,
            dir.display()
        ),
    );
    s.run("C-c 1");
    let note = |s: &mut Server| {
        s.eval(r#"(unless (string-contains? (hash-ref (ui-state "*agent-start*") 'note) "were removed") (error (hash-ref (ui-state "*agent-start*") 'note)))"#)
    };
    let end = Instant::now() + Duration::from_secs(20);
    while let Err(why) = note(&mut s) {
        assert!(Instant::now() < end, "{why}");
        s.take_reports();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!made.exists(), "{} is still there", made.display());
    assert_eq!(git(&["branch", "--list", "agent/try"]), "");
    // A branch of that name is there already: nothing is made, the picker says why, and
    // the branch is not touched.
    git(&["branch", "agent/try"]);
    s.run("C-c 1");
    s.eval(r#"(let ([note (hash-ref (ui-state "*agent-start*") 'note)]) (when (or (equal? note "") (string-contains? note "removed")) (error note)))"#)
        .unwrap();
    assert!(!made.exists());
    assert_ne!(git(&["branch", "--list", "agent/try"]), "");
    let _ = std::fs::remove_dir_all(made.parent().unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_agent_for_a_terminal_on_a_host_runs_through_ssh_in_its_folder_there() {
    let _turn = terminals_turn();
    let mut s = Server::new();
    s.eval(
        r#"(define tab (agent-terminal-launch-on! "Remote test" "claude" (list "--x") "~/my work" "ssh:devbox"))
           (unless (string-contains? tab "@ devbox") (error "the tab names the host" tab))
           (define mine (car (filter (lambda (r) (equal? (car r) tab)) (agent-terminal-take!))))
           (define command (list-tail mine 2))
           (unless (and (member "ssh" command) (member "-t" command) (member "devbox" command))
             (error "not an ssh -t command" command))
           (define script (car (reverse command)))
           (unless (and (string-contains? script "HOME") (string-contains? script "/my work")
                        (string-contains? script "claude") (string-contains? script "--x"))
             (error "the script" script))
           (unless (member (list tab "running" "devbox") (agent-terminals)) (error "the host is not kept"))
           (unless (equal? (%agent-at-host "proj" "devbox") "proj @ devbox") (error "where"))
           (define (login host user) (%agent-login (hash 'host host 'user user)))
           (unless (equal? (login "ssh:box" "ada") "ssh:ada@box") (error "ssh user"))
           (unless (equal? (login "tailscale:pi.ts.net" "ada") "tailscale:ada@pi.ts.net") (error "tailscale user"))
           (unless (equal? (login "box" "ada") "ada@box") (error "plain user"))
           (unless (equal? (login "ssh:bo@box" "ada") "ssh:bo@box") (error "a user typed stays"))
           (unless (equal? (login "ssh:box" "") "ssh:box") (error "no user"))"#,
    )
    .unwrap();
    assert!(
        s.eval(r#"(agent-terminal-launch-on! "x" "claude" (list) "~" "ssh:-oProxyCommand=x")"#)
            .is_err()
    );
}

#[test]
fn a_host_that_cannot_be_reached_is_said_in_the_picker() {
    let mut s = Server::new();
    s.command(
        "t-begin",
        "C-c 1",
        r#"(ui-open! cx "agent-picker" %agent-picker)
           (ui-set-state! cx %agent-picker
             (%agent-begin! cx (hash 'agents (%agent-choices) 'agent (%agent-first-terminal (%agent-choices)) 'project "/tmp" 'prompt "" 'note ""
                                     'worktree #f 'branch "" 'host "ssh:vyne-test.invalid" 'hosts (list)
                                     'folder "" 'clone #f 'carry #f)))"#,
    );
    s.run("C-c 1");
    let note = |s: &mut Server| {
        s.eval(r#"(unless (string-contains? (hash-ref (ui-state "*agent-start*") 'note) "Cannot reach vyne-test.invalid") (error (hash-ref (ui-state "*agent-start*") 'note)))"#)
    };
    let end = Instant::now() + Duration::from_secs(30);
    while let Err(why) = note(&mut s) {
        assert!(Instant::now() < end, "{why}");
        s.take_reports();
        std::thread::sleep(Duration::from_millis(50));
    }
    // An ACP agent on a host is not started: the picker says to choose a terminal one.
    s.eval(
        r#"(let ([state (%agent-begin! #f (hash 'agents (list (list "acp" "x (ACP)" "agent panel" #t "x" "x" "" #f)) 'agent 0
                                              'project "/tmp" 'prompt "" 'note "" 'worktree #f 'branch ""
                                              'host "ssh:box" 'hosts (list) 'folder "" 'clone #f 'carry #f))])
             (unless (string-contains? (hash-ref state 'note) "runs in a terminal") (error (hash-ref state 'note))))"#,
    )
    .unwrap();
    s.eval(r#"(unless (= (%agent-first-terminal (list (list "acp") (list "terminal"))) 1) (error "first"))"#)
        .unwrap();
}

#[test]
fn an_agent_in_a_project_on_another_machine_runs_there_in_a_terminal() {
    let _turn = terminals_turn();
    let mut s = Server::new();
    // An ACP agent runs on this machine, so it is not started for a project there.
    s.eval(
        r#"(let ([state (%agent-begin! #f (hash 'agents (list (list "acp" "x (ACP)" "agent panel" #t "x" "x" "" #f)) 'agent 0
                                              'project "/ssh:me@vyne-test.invalid:/srv/app/" 'prompt "" 'note "" 'worktree #f 'branch ""
                                              'host "" 'hosts (list) 'folder "" 'clone #f 'carry #f))])
             (unless (string-contains? (hash-ref state 'note) "runs in a terminal there") (error (hash-ref state 'note))))"#,
    )
    .unwrap();
    // A terminal one is started in the project's folder, which runs it on that machine,
    // though the program is not on this machine's PATH.
    s.command(
        "t-remote",
        "C-c 1",
        r#"(ui-open! cx "agent-picker" %agent-picker)
           (ui-set-state! cx %agent-picker
             (%agent-begin! cx (hash 'agents (list (list "terminal" "Claude Code (terminal)" "terminal" #f "claude" "Claude Code" "" #f)) 'agent 0
                                     'project "/ssh:me@vyne-test.invalid:/srv/app/" 'prompt "" 'note ""
                                     'worktree #f 'branch "" 'host "" 'hosts (list) 'folder "" 'clone #f 'carry #f)))"#,
    );
    s.run("C-c 1");
    let heard = s.heard();
    assert!(
        heard
            .iter()
            .any(|said| said.contains("Started Claude Code on me@vyne-test.invalid in")),
        "{heard:?}"
    );
}

#[test]
fn a_terminal_agent_a_task_readied_on_a_host_is_started_by_agent_started() {
    let _turn = terminals_turn();
    let mut s = Server::new();
    // As the picker's task answers once the folder there is ready; the .invalid host keeps it
    // offline, and ssh fails inside the terminal after the tab is made.
    s.command(
        "t-ready",
        "C-c 1",
        r#"(ui-open! cx "agent-picker" %agent-picker)
           (start-task! cx "t" "agent-started"
             (lambda () (list "terminal" "Claude Code" "claude" "/tmp" "ssh:vyne-test.invalid")))"#,
    );
    s.run("C-c 1");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        s.settle();
        let heard = s.heard();
        if heard
            .iter()
            .any(|said| said.contains("Started Claude Code on ssh:vyne-test.invalid"))
        {
            break;
        }
        assert!(Instant::now() < end, "{heard:?}");
        s.take_reports();
        std::thread::sleep(Duration::from_millis(50));
    }
    s.eval(r#"(unless (pair? (filter (lambda (t) (equal? (list-ref t 2) "vyne-test.invalid")) (agent-terminals))) (error "not started"))"#)
        .unwrap();
}

#[test]
fn the_folder_prompt_lists_the_folders_of_what_is_typed_and_a_choice_fills_the_field() {
    let top = std::env::temp_dir().join(format!("vyne-browse-{}", std::process::id()));
    for sub in ["b", "a/inner", ".hidden"] {
        std::fs::create_dir_all(top.join(sub)).unwrap();
    }
    let top = top.canonicalize().unwrap();
    let t = top.display();
    let mut s = Server::new();
    // The source, as the prompt runs it; host "" lists this machine, as folder-list does.
    s.eval(&format!(
        r#"(let ([found (map car ((%agent-remote-folders "") "{t}/"))])
             (unless (equal? found (list "{t}/" "{t}/a/" "{t}/b/")) (error found)))"#
    ))
    .unwrap();
    s.eval(&format!(
        r#"(let ([found ((%agent-remote-folders "") "{t}/none/x")])
             (unless (and (= (length found) 2) (string-contains? (cadr (car found)) "not a folder")) (error found)))"#
    ))
    .unwrap();
    s.eval(r#"(unless (and (equal? (%agent-no-slash "~/w/") "~/w") (equal? (%agent-no-slash "/") "/")) (error "slash"))"#)
        .unwrap();
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn a_command_asked_for_is_drawn_in_a_box_with_the_keys_that_answer_it() {
    let Some(program) = fake() else { return };
    let dir = std::env::temp_dir().join(format!("vyne-agent-ask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Server::new();
    s.eval(&format!(
        r#"(acp-define-agent! "fake" "{}" (list "1") #t)
           (define sid (acp-start! "fake" "{}"))
           (acp-prompt! sid "ask" (list))"#,
        program.display(),
        dir.display()
    ))
    .unwrap();
    eventually(
        &mut s,
        r#"(unless (pair? (filter (lambda (r) (equal? (car r) "ask")) (acp-snapshot sid)))
             (error "not asked yet"))"#,
    );
    // The command and its folder come as cells of their own.
    s.eval(&format!(
        r#"(define ask (car (filter (lambda (r) (equal? (car r) "ask")) (acp-snapshot sid))))
           (unless (and (equal? (list-ref ask 7) "cargo test") (equal? (list-ref ask 8) "{}"))
             (error "command and folder" ask))
           "#,
        dir.display()
    ))
    .unwrap();
    s.eval("(%agent-ask-view ask (acp-snapshot sid))").unwrap();
    s.eval("(acp-stop! sid)").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn steps_are_one_line_rows_that_tab_folds_and_a_hunk_says_its_line() {
    let Some(program) = fake() else { return };
    let dir = std::env::temp_dir().join(format!("vyne-agent-tab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let mut s = Server::new();
    s.open(A, file.to_str().unwrap(), "a\nb\nc\nd\ne\n");
    s.eval(&format!(
        r#"(acp-define-agent! "fake" "{}" (list "1") #t)
           (define sid (acp-start! "fake" "{}"))
           (acp-prompt! sid "steps {}" (list))"#,
        program.display(),
        dir.display(),
        file.display()
    ))
    .unwrap();
    // The agent reads, queues a command and asks to edit: three steps and a question.
    eventually(
        &mut s,
        r#"(let ([rows (acp-snapshot sid)])
             (unless (and (= 3 (length (filter (lambda (r) (equal? (car r) "tool")) rows)))
                          (= 1 (length (filter (lambda (r) (equal? (car r) "ask")) rows))))
               (error "not yet")))"#,
    );
    // The hunk row carries its line (the first), and the edit step finds its question.
    s.eval(
        r#"(let* ([rows (acp-snapshot sid)]
                  [hunk (car (filter (lambda (r) (equal? (car r) "hunk")) rows))]
                  [edit (car (filter (lambda (r) (and (equal? (car r) "tool") (equal? (list-ref r 1) "e1"))) rows))])
             (unless (equal? "1" (list-ref hunk 8)) (error "no line in the hunk row"))
             (unless (%agent-tool-ask edit rows) (error "the edit step has no question"))
             (unless (= 1 (length (%agent-inline-asks rows))) (error "not drawn inside its step")))"#,
    )
    .unwrap();
    s.command("t-open", "C-c 1", "(%agent-open! cx sid)");
    s.command(
        "t-sync",
        "C-c 2",
        r#"(%agent-sync! cx (ui-state "*agent*"))"#,
    );
    s.run("C-c 1");
    s.run("C-c 2");
    // Shut by default: the finished read and the queued run. Open: the edit that waits for you.
    let shut = r#"(let* ([st (ui-state "*agent*")] [rows (hash-ref st 'rows)]
                         [shut (lambda (id) (%agent-tool-shut? st rows (car (filter (lambda (r) (and (equal? (car r) "tool") (equal? (list-ref r 1) id))) rows))))])
                    (list (shut "r1") (shut "q1") (shut "e1")))"#;
    let check = |s: &mut Server, want: &str| {
        s.eval(&format!(
            r#"(unless (equal? {shut} (list {want})) (error "folds" {shut}))"#
        ))
        .unwrap();
    };
    check(&mut s, "#t #t #f");
    // TAB folds the newest open step, the edit.
    s.run("TAB");
    check(&mut s, "#t #t #t");
    // Everything folded: TAB opens them all.
    s.run("TAB");
    check(&mut s, "#f #f #f");
    // Then it folds the newest again, and a step's own arrow opens one.
    s.run("TAB");
    check(&mut s, "#f #f #t");
    // What it proposes is drawn in the buffer of the file: its old line marked and in red, its new one and a note below.
    s.command(
        "t-draw",
        "C-c 6",
        r#"(%agent-draw! cx (hash-ref (ui-state "*agent*") 'rows))"#,
    );
    s.run("C-c 6");
    let heard = s.heard();
    assert!(heard.is_empty(), "{heard:?}");
    s.eval("(define %dbg 0)").unwrap();
    s.eval(r#"(unless (= 4 (length %agent-deco)) (error "not drawn" %agent-deco))"#)
        .unwrap();
    s.eval("(acp-stop! sid)").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn p_and_e_are_the_panels_only_while_a_plan_runs_and_nothing_is_typed() {
    let mut s = Server::new();
    s.eval(
        r#"(let* ([rows (list (list "meta" "1" "x" "running") (list "plan" "a" "in_progress"))]
                   [st (hash 'draft "" 'lines (list))])
             (unless (%agent-quick? st rows) (error "quick keys off while the plan runs"))
             (when (%agent-quick? (hash 'draft "p" 'lines (list)) rows) (error "on while typing"))
             (when (%agent-quick? (hash 'draft "" 'lines (list "first line")) rows) (error "on while a line is typed"))
             (when (%agent-quick? st (list (list "meta" "1" "x" "idle") (list "plan" "a" "in_progress")))
               (error "on while idle")))"#,
    )
    .unwrap();
}

#[test]
fn an_at_that_starts_a_word_opens_the_mention_list_and_a_selection_names_its_lines() {
    let mut s = Server::new();
    s.eval(
        r#"(unless (equal? (%agent-mention-token "look at @sr") "sr") (error "token"))
           (unless (equal? (%agent-mention-token "@") "") (error "bare at"))
           (when (%agent-mention-token "mail me@x.org") (error "an at inside a word"))
           (when (%agent-mention-token "@a b") (error "a space ends it"))
           (when (%agent-mention-token "nothing") (error "no at"))"#,
    )
    .unwrap();
    s.open(A, "/tmp/mention-me.rs", "fn main() {}\n");
    s.eval("(define %rows 0)").unwrap();
    s.command(
        "t-rows",
        "C-c 8",
        r#"(set! %rows (%agent-mention-rows cx ""))"#,
    );
    s.run("C-c 8");
    s.eval(r#"(unless (and (= 1 (length (filter (lambda (r) (starts-with? (car r) "buffer:")) %rows)))) (error "rows" %rows))"#)
        .unwrap();
    // The selection the panel was opened with is offered first, and says its lines.
    s.eval(r#"(set! %agent-selection (list "selection" "selection 40–41" "a.rs" "x"))"#)
        .unwrap();
    s.run("C-c 8");
    s.eval(r#"(unless (and (equal? "selection" (car (car %rows))) (equal? "▌ @selection  lines 40–41" (list-ref (car %rows) 2))) (error "rows" %rows))"#)
        .unwrap();
    // A line of a buffer by its bytes, for the red of a replaced line.
    s.command(
        "t-span",
        "C-c 9",
        r#"(set! %rows (buffer-line-range-of cx (buffer-id cx (buffer-name cx)) 0))"#,
    );
    s.run("C-c 9");
    s.eval(r#"(unless (equal? %rows (list 0 12)) (error "span" %rows))"#)
        .unwrap();
}
