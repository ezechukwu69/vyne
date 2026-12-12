//! Formatting and linting with external tools, which here are shell scripts.

use std::fs;
use std::sync::Arc;

use vyne_server::{Options, Recovery};

use super::common::{self, Directory, Silent, TestClient};

const TOOLS: &str = r#"
(set-setting! 'format-on-save #t)
(set-setting! 'tool-seconds 8)
;; The runner may have shellcheck, whose findings would come first.
(define-linter! "sh-mode" "shellcheck" (list) "" (list))
(define-formatter! "sh-mode" (list (list "sh" "-c" "text=$(cat); : > STARTED; sleep 2; printf '%s\\n' \"$text\" | tr a-z A-Z")))
(define-linter! "sh-mode" "mine" (list "sh" "-c" "echo '-:2:3: warning: odd'; exit 1")
  "^-:(\\d+):(\\d+): (\\w+): (.*)$" (list))
"#;

const TRUST: &str = "M-x t r u s t - p r o j e c t - t o o l s RET";

#[test]
fn tools_format_and_lint_beside_typing_once_the_project_is_trusted() {
    let d = Directory::new();
    let init = d.file("init.scm", TOOLS);
    let server = common::isolated(Options {
        spawn: Arc::new(Silent),
        init: Some(init.into()),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    let file = d.file("a.sh", "one\ntwo\n");
    let read = || fs::read_to_string(&file).unwrap();
    client.show(&file);

    // Untrusted: saving runs nothing and says how to allow it.
    client.run("x");
    client.run("C-x C-s");
    client.hear("trust-project-tools");
    client.until(|_| read() == "xone\ntwo\n");
    client.run(TRUST);
    client.hear("Tools may run");

    // The file is written at once, then formatted and written again.
    client.run("y");
    client.run("C-x C-s");
    client.until(|_| read() == "xyone\ntwo\n");
    client.hear("Formatted");
    client.until(|_| read() == "XYONE\nTWO\n");
    client.until(|client| client.text().starts_with("XYONE\nTWO"));
    // Saving what was formatted runs no formatter again, and it is linted anew.
    let started = d.file("STARTED", "");
    fs::remove_file(&started).unwrap();
    client.run("C-p M-x n e x t - d i a g n o s t i c RET");
    client.hear("odd");
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(!fs::exists(&started).unwrap(), "the formatter ran again");

    // What was typed while the formatter ran is kept, and its result is dropped.
    client.run("z");
    client.said.clear();
    client.run("C-x C-s");
    // Typed only once the formatter has read the text. The server is quiet while it
    // runs, so the file is watched itself rather than on what the server says.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !fs::exists(&started).unwrap() {
        assert!(
            std::time::Instant::now() < deadline,
            "the formatter never started"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    client.run("q");
    client.hear("the text changed while");
    // Neither what was typed is lost nor the rest laid out.
    let text = client.text();
    assert!(text.contains('z') && text.contains('q'), "{text}");

    // The linter's finding is a diagnostic like a server's.
    client.run("M-x l i n t - b u f f e r RET");
    client.run("C-p M-x n e x t - d i a g n o s t i c RET");
    client.hear("odd");

    // And in the list of them, whose keys go there and format.
    client.run("C-c !");
    client.until(|client| client.text().contains("a surface"));
    client.said.clear();
    client.run("RET");
    client.hear("odd");
    // Back at the file; where z and q went depends on where the cursor was.
    client.until(|client| client.window().name == "a.sh");
    client.run("C-c !");
    client.until(|client| client.text().contains("a surface"));
    client.said.clear();
    client.run("f");
    client.hear("ormat");
    // Formatted: the z and q typed before are capitals now, wherever they went.
    client.until(|client| client.text().contains('Z') && client.text().contains('Q'));

    // One that never ends is ended, and typing goes on meanwhile.
    client.run("M-: ( d e f i n e - f o r m a t t e r ! SPC \" s h - m o d e \" SPC ( l i s t SPC ( l i s t SPC \" s l e e p \" SPC \" 3 0 \" ) ) ) RET");
    client.run("C-c c f");
    client.run("k");
    assert!(client.text().contains('k'));
    client.hear("took longer");
    server.stop().unwrap();
}

#[test]
fn save_and_quit_waits_for_the_formatter() {
    let d = Directory::new();
    let init = d.file("init.scm", TOOLS);
    let server = common::isolated(Options {
        spawn: Arc::new(Silent),
        init: Some(init.into()),
        quit_when_alone: true,
        recovery: Some(Recovery {
            directory: d.path("recovery").into(),
            every: std::time::Duration::from_secs(3600),
        }),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    let file = d.file("a.sh", "one\n");
    client.show(&file);
    client.run(TRUST);
    client.hear("Tools may run");
    client.run("x C-x C-c");
    client.until(|client| {
        let view = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        view.is_some_and(|prompt| prompt.label == "a.sh has unsaved changes: ")
    });
    client.press("s a v e RET");
    client.ends();
    // Read at once: the formatter sleeps for two seconds before the second write.
    assert_eq!(fs::read_to_string(&file).unwrap(), "XONE\n");
    server.wait().unwrap();
}

#[test]
fn a_pause_in_typing_lints_when_asked_to() {
    let d = Directory::new();
    let init = d.file(
        "init.scm",
        r#"
(set-setting! 'lint-on-idle #t)
(set-setting! 'lint-on-save #f)
;; The runner may have shellcheck, whose findings would come first.
(define-linter! "sh-mode" "shellcheck" (list) "" (list))
(define-linter! "sh-mode" "mine" (list "sh" "-c" "echo '-:1:1: warning: idle'; exit 1")
  "^-:(\\d+):(\\d+): (\\w+): (.*)$" (list))
"#,
    );
    let server = common::isolated(Options {
        spawn: Arc::new(Silent),
        init: Some(init.into()),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    client.show(&d.file("a.sh", "one\n"));
    client.run(TRUST);
    client.hear("Tools may run");
    client.run("x");
    std::thread::sleep(std::time::Duration::from_secs(3));
    client.run("M-x n e x t - d i a g n o s t i c RET");
    client.hear("idle");
    server.stop().unwrap();
}

/// A server that ends with its last client, and a saved file whose formatter, which
/// takes `seconds`, has just started.
fn formatting_in(d: &Directory, seconds: u32) -> (vyne_server::Server, TestClient) {
    let tools = TOOLS.replace("sleep 2", &format!("sleep {seconds}"))
        + r#"(define-command "t-force" "user" "Leave." "C-c z q" (lambda (cx) (disconnect-anyway! cx)))
(bind-key "C-c z q" "t-force")
"#;
    let init = d.file("init.scm", &tools);
    let server = common::isolated(Options {
        spawn: Arc::new(Silent),
        init: Some(init.into()),
        quit_when_alone: true,
        recovery: Some(Recovery {
            directory: d.path("recovery").into(),
            every: std::time::Duration::from_secs(3600),
        }),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    let file = d.file("a.sh", "one\n");
    client.show(&file);
    client.run(TRUST);
    client.hear("Tools may run");
    client.run("x C-x C-s");
    let deadline = std::time::Instant::now() + common::LIMIT;
    while !fs::exists(d.path("STARTED")).unwrap() {
        assert!(std::time::Instant::now() < deadline, "no formatter started");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    (server, client)
}

#[test]
fn leaving_says_it_waits_for_a_formatter_and_c_g_calls_it_off() {
    let d = Directory::new();
    let (server, mut client) = formatting_in(&d, 4);
    client.run("C-x C-c");
    // Where a client draws it from, not only as a message sent.
    let shown = |client: &TestClient, text: &str| {
        let message = client
            .view
            .as_ref()
            .and_then(|view| view.message.as_deref());
        message.is_some_and(|message| message.starts_with(text))
    };
    client.until(|client| shown(client, "Waiting for a formatter before leaving"));
    client.run("C-g");
    client.until(|client| shown(client, "Not leaving"));
    // The formatter ends, and the client it no longer holds stays.
    client.until(|client| client.text().starts_with("XONE"));
    client.run("y");
    client.until(|client| client.text().starts_with("yXONE"));
    assert!(client.closed.is_none(), "it left after all");
    // Left alone this time: it goes once the formatter is done.
    client.run("C-x C-s");
    client.press("C-x C-c");
    client.ends();
    server.wait().unwrap();
    assert_eq!(fs::read_to_string(d.path("a.sh")).unwrap(), "YXONE\n");
}

#[test]
fn a_forced_leave_never_waits_for_a_formatter() {
    let d = Directory::new();
    let (server, mut client) = formatting_in(&d, 20);
    let asked = std::time::Instant::now();
    client.press("C-c z q");
    client.ends();
    server.wait().unwrap();
    assert!(
        asked.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        asked.elapsed()
    );
}
