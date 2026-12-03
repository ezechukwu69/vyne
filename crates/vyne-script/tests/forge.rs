//! Code review on the forge (R1a): the `vc` package's `R` against a GitHub that is a
//! small server on this machine, with canned answers. The keychain and `gh` are never
//! asked: a server on this machine is asked with a token the test gives. No test needs
//! the internet.

mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

use common::*;
use serde_json::{Value, json};

const TOKEN: &str = "sekrit-token-4242";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    /// Every answer is a rate limit.
    Limited,
    /// Every answer is an error that says what it was asked with.
    Echo,
    /// Submitting a review is refused as GitHub does, with reasons; reads are as normal.
    Refusing,
}

const PATCH: &str = "@@ -1,3 +1,5 @@\n fn a() {}\n-fn b() {}\n+fn b() { 1 }\n+fn c() {}\n+// \u{1b}[31mred\u{1b}[0m\n fn d() {}";

fn files(page: u64) -> Value {
    let all: Vec<Value> = (0..103)
        .map(|i| match i {
            0 => json!({"filename": "src/lib.rs", "status": "modified", "additions": 3, "deletions": 1, "patch": PATCH}),
            1 => json!({"filename": "img.png", "status": "added", "additions": 0, "deletions": 0}),
            2 => json!({"filename": "new.rs", "previous_filename": "old.rs", "status": "renamed",
                        "additions": 0, "deletions": 0, "patch": "@@ -1 +1 @@\n-a\n+b"}),
            _ => json!({"filename": format!("f{i}.txt"), "status": "added", "additions": 1, "deletions": 0,
                        "patch": "@@ -0,0 +1 @@\n+x"}),
        })
        .collect();
    Value::Array(
        all.into_iter()
            .skip(100 * (page as usize - 1))
            .take(100)
            .collect(),
    )
}

fn answer(
    method: &str,
    path: &str,
    mode: Mode,
    sent: &str,
    body: &str,
) -> (u16, Vec<(String, String)>, String) {
    let none = Vec::new();
    match mode {
        Mode::Limited => {
            let headers = vec![
                ("x-ratelimit-remaining".to_owned(), "0".to_owned()),
                ("retry-after".to_owned(), "90".to_owned()),
            ];
            return (403, headers, json!({"message": "rate limit"}).to_string());
        }
        Mode::Echo => {
            return (
                500,
                none,
                json!({"message": format!("bad request {sent}")}).to_string(),
            );
        }
        Mode::Refusing if method == "POST" && path.ends_with("/reviews") => {
            let said = json!({"message": "Unprocessable \u{1b}[31mEntity", "errors": ["Pull request review thread line must be part of the diff", {"message": "second reason"}]});
            return (422, none, said.to_string());
        }
        Mode::Normal | Mode::Refusing => {}
    }
    let page = path
        .split("&page=")
        .nth(1)
        .and_then(|n| n.split('&').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    let body = match (method, path.split('?').next().unwrap_or("")) {
        ("GET", "/user") => json!({"login": "me"}),
        ("GET", "/repos/acme/widgets/pulls") => json!([{"number": 7}]),
        ("GET", "/repos/acme/widgets/pulls/7") => json!({
            "title": "Fix \u{1b}[31mthe\u{1b}[0m bug", "body": "Line one\nline two", "user": {"login": "alice"},
            "state": "open", "merged": false, "draft": false, "html_url": "https://github.com/acme/widgets/pull/7", "node_id": "PR_node",
            "base": {"ref": "main", "sha": "b1"}, "head": {"ref": "feature", "sha": "c3"}}),
        ("GET", "/repos/acme/widgets/commits/c3/check-runs") => json!({"check_runs": [
            {"name": "build", "status": "completed", "conclusion": "success"},
            {"name": "lint", "status": "completed", "conclusion": "failure"},
            {"name": "deploy", "status": "in_progress", "conclusion": null}]}),
        ("GET", "/repos/acme/widgets/pulls/7/commits") => json!([
            {"sha": "c1aaaaaaaa", "commit": {"message": "first commit\n\nbody", "author": {"name": "A"}}, "author": {"login": "alice"}},
            {"sha": "c2bbbbbbbb", "commit": {"message": "second", "author": {"name": "B"}}, "author": null},
            {"sha": "c3cccccccc", "commit": {"message": "third", "author": {"name": "A"}}, "author": {"login": "alice"}}]),
        ("GET", "/repos/acme/widgets/pulls/7/reviews") => json!([
            {"user": {"login": "me"}, "state": "COMMENTED", "commit_id": "c1aaaaaaaa"},
            {"user": {"login": "bob"}, "state": "APPROVED", "commit_id": "c3cccccccc"}]),
        ("GET", "/repos/acme/widgets/pulls/7/files") => files(page),
        ("POST", "/repos/acme/widgets/pulls/7/reviews") => json!({"id": 1}),
        ("POST", "/repos/acme/widgets/pulls/7/comments/101/replies") => json!({"id": 2}),
        ("POST", "/graphql") if body.contains("viewerViewedState") => {
            json!({"data": {"repository": {"pullRequest": {"files": {
            "pageInfo": {"hasNextPage": false, "endCursor": null},
            "nodes": [{"path": "src/lib.rs", "viewerViewedState": "VIEWED"}, {"path": "img.png", "viewerViewedState": "UNVIEWED"}]}}}}})
        }
        ("POST", "/graphql") if body.contains("mutation") => json!({"data": {"ok": {}}}),
        ("POST", "/graphql") => json!({"data": {"repository": {"pullRequest": {"reviewThreads": {
            "pageInfo": {"hasNextPage": false, "endCursor": null},
            "nodes": [
              {"id": "T1", "isResolved": false, "isOutdated": false, "path": "src/lib.rs", "line": 2, "startLine": null,
               "diffSide": "RIGHT", "comments": {"nodes": [
                 {"databaseId": 101, "body": "Please \u{1b}[1mnote\u{1b}[0m this\nsecond line", "createdAt": "2026-12-01T10:00:00Z", "author": {"login": "bob"}},
                 {"body": "ok", "createdAt": "2026-12-02T10:00:00Z", "author": {"login": "carol"}}]}},
              {"id": "T2", "isResolved": true, "isOutdated": false, "path": "src/lib.rs", "line": 2, "startLine": null,
               "diffSide": "LEFT", "comments": {"nodes": [
                 {"body": "done", "createdAt": "2026-12-01T10:00:00Z", "author": {"login": "dave"}}]}},
              {"id": "T3", "isResolved": false, "isOutdated": true, "path": "src/lib.rs", "line": null, "startLine": null,
               "diffSide": "RIGHT", "comments": {"nodes": [
                 {"body": "old remark", "createdAt": "2026-11-01T10:00:00Z", "author": {"login": "erin"}}]}}]}}}}}),
        _ => return (404, none, "{}".to_owned()),
    };
    (200, Vec::new(), body.to_string())
}

/// A server whose address is returned, and what it was asked, by request line and the
/// headers' names and values.
fn serve(mode: Mode) -> (String, Arc<Mutex<Vec<String>>>) {
    let (url, asked, _) = serve_with_bodies(mode);
    (url, asked)
}

/// A request as the server saw it.
type Sent = (String, String, String);
type Served = (String, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<Sent>>>);

/// As `serve`, also telling every request's method, path and body.
fn serve_with_bodies(mode: Mode) -> Served {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let kept_bodies = Arc::clone(&bodies);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let kept = Arc::clone(&kept);
            let kept_bodies = Arc::clone(&kept_bodies);
            thread::spawn(move || handle(stream, mode, &kept, &kept_bodies));
        }
    });
    (url, asked, bodies)
}

fn handle(
    mut stream: TcpStream,
    mode: Mode,
    asked: &Mutex<Vec<String>>,
    bodies: &Mutex<Vec<Sent>>,
) {
    let mut said = Vec::new();
    let mut chunk = [0; 4096];
    let end = loop {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => said.extend_from_slice(&chunk[..n]),
        }
        if let Some(at) = said.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&said[..end]).into_owned();
    let length = head
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length: ")
                .map(str::to_owned)
        })
        .and_then(|n| n.trim().parse::<usize>().ok())
        .unwrap_or(0);
    while said.len() < end + length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => said.extend_from_slice(&chunk[..n]),
        }
    }
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let (method, path) = (
        first.next().unwrap_or("").to_owned(),
        first.next().unwrap_or("").to_owned(),
    );
    let authorization = head
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with("authorization:"))
        .unwrap_or("")
        .to_owned();
    let accept = head
        .lines()
        .filter(|line| line.to_ascii_lowercase().starts_with("accept:"))
        .count();
    asked.lock().unwrap().push(format!(
        "{method} {path} [{authorization}] accepts={accept}"
    ));
    let sent = String::from_utf8_lossy(&said[end..]).into_owned();
    bodies
        .lock()
        .unwrap()
        .push((method.clone(), path.clone(), sent.clone()));
    let (status, headers, body) = answer(&method, &path, mode, &authorization, &sent);
    let mut reply = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n");
    for (name, value) in headers {
        reply.push_str(&format!("{name}: {value}\r\n"));
    }
    reply.push_str(&format!(
        "content-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    ));
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn git(directory: &Directory, arguments: &[&str]) {
    let done = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(arguments)
        .current_dir(&directory.0)
        .status()
        .unwrap();
    assert!(done.success(), "git {arguments:?}");
}

/// A repository on the branch `feature`, which follows `origin/feature` of a GitHub.
fn repository(test: &str) -> Directory {
    let directory = Directory::with(test, &[]);
    git(&directory, &["init", "-q", "-b", "feature"]);
    std::fs::write(directory.0.join("a.txt"), "a\n").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-q", "-m", "first"]);
    git(
        &directory,
        &["remote", "add", "origin", "git@github.com:acme/widgets.git"],
    );
    git(&directory, &["config", "branch.feature.remote", "origin"]);
    git(
        &directory,
        &["config", "branch.feature.merge", "refs/heads/feature"],
    );
    directory
}

fn server_for(r: &Directory, url: &str) -> Server {
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    s.eval(&format!(
        "(set! vc-forge-base \"{url}\") (%forge-test-token! \"{TOKEN}\")"
    ))
    .unwrap();
    visit(&mut s, &format!("{}/a.txt", r.0.display()), "a\n");
    s.settle();
    s
}

/// The text of a buffer, once it is there and no longer says it is reading.
fn buffer_text(s: &Server, name: &str) -> Option<String> {
    let (_, open) = s.editor.buffers().find(|(_, open)| open.name() == name)?;
    Some(open.buffer().text().to_string())
}

fn review(s: &mut Server, name: &str) -> String {
    until(s, |s| {
        buffer_text(s, name)
            .is_some_and(|text| !text.starts_with("Reading") && !text.starts_with("Looking"))
    });
    buffer_text(s, name).unwrap()
}

/// What is said until it says something with the needle.
fn heard_until(s: &mut Server, needle: &str) -> String {
    let mut heard = s.heard();
    while !heard.iter().any(|said| said.contains(needle)) {
        s.next_report();
        s.settle();
        heard.extend(s.heard());
    }
    heard.join(" | ")
}

#[test]
fn review_shows_the_header_the_files_and_the_threads_on_their_lines() {
    let (url, asked) = serve(Mode::Normal);
    let r = repository("forge-review");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    let text = review(&mut s, "*review: acme/widgets*");
    let lines: Vec<&str> = text.lines().collect();

    // The header: an escape in the title is gone, and so is every control character.
    assert_eq!(lines[0], "Review:   acme/widgets#7  Fix the bug", "{text}");
    assert_eq!(lines[1], "Author:   alice   open", "{text}");
    assert_eq!(lines[2], "Branch:   main ← feature", "{text}");
    assert!(
        text.contains("Checks:   1 passed, 1 failed, 1 pending"),
        "{text}"
    );
    assert!(
        text.contains("  ✓ build\n")
            && text.contains("  ✗ lint  (failure)\n")
            && text.contains("  … deploy  (in_progress)\n"),
        "{text}"
    );
    // The user's last review was of the first commit: two commits since.
    assert!(
        text.contains("Commits (3)  2 since your last review"),
        "{text}"
    );
    assert!(
        text.contains("  c1aaaaa first commit  · alice") && text.contains("  c2bbbbb second  · B"),
        "{text}"
    );
    assert!(
        text.contains("Description\n  Line one\n  line two"),
        "{text}"
    );
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{text:?}"
    );

    // Files, over both pages of the list, and a patch drawn as hunks are.
    assert!(
        text.contains("▾ modified  src/lib.rs  +3 −1  viewed\n"),
        "{text}"
    );
    assert!(text.contains("▾ added     img.png  +0 −0\n"), "{text}");
    assert!(
        text.contains("▾ renamed   old.rs -> new.rs  +0 −0"),
        "{text}"
    );
    assert!(
        text.contains("(no text changes to show: a binary file, or one too large)"),
        "{text}"
    );
    assert!(text.contains("▾ added     f102.txt  +1 −0"), "{text}");
    assert!(text.contains("@@ -1,3 +1,5 @@\n    fn a() {}\n  − fn b() {}\n  + fn b() { 1 }\n  + fn c() {}\n  + // red\n    fn d() {}\n"), "{text}");
    // The outdated thread is listed under its file.
    assert!(text.contains("  [outdated] erin: old remark\n"), "{text}");

    // Threads sit above the lines they are on: the open one on the new line 2, the
    // resolved one, folded, on the old line 2.
    let buffer = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*review: acme/widgets*")
        .unwrap()
        .0;
    let decorations = s.editor.decorations(buffer).to_vec();
    let line_of = |wanted: &str| lines.iter().position(|line| *line == wanted).unwrap();
    let new_two = line_of("  + fn b() { 1 }");
    let old_two = line_of("  − fn b() {}");
    let on = |line: usize| -> Vec<String> {
        decorations
            .iter()
            .filter(|d| d.line == line)
            .map(|d| d.text.clone())
            .collect()
    };
    assert_eq!(
        on(new_two),
        [
            "  ┃ bob · 2026-12-01",
            "  ┃ Please note this",
            "  ┃ second line",
            "  ┃ carol · 2026-12-02",
            "  ┃ ok"
        ]
    );
    assert_eq!(on(old_two), ["  ✓ resolved · dave: done"]);
    assert_eq!(decorations.len(), 6);
    assert!(
        decorations
            .iter()
            .all(|d| !d.text.chars().any(char::is_control))
    );

    // Only reads were asked, with the token and one Accept header.
    let asked = asked.lock().unwrap();
    assert!(
        asked
            .iter()
            .all(|line| line.starts_with("GET ") || line.starts_with("POST /graphql ")),
        "{asked:?}"
    );
    assert!(
        asked
            .iter()
            .all(|line| line.contains(&format!("Bearer {TOKEN}")) && line.ends_with("accepts=1")),
        "{asked:?}"
    );
    assert!(
        asked.iter().any(|line| line.contains("page=2")),
        "{asked:?}"
    );
    assert!(
        asked
            .iter()
            .any(|line| line.contains("head=acme%3Afeature")),
        "{asked:?}"
    );
}

#[test]
fn n_and_p_go_between_files_and_g_reads_again() {
    let (url, asked) = serve(Mode::Normal);
    let r = repository("forge-review-keys");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.run("R");
    review(&mut s, "*review: acme/widgets*");
    s.command("probe-line", "C-c l", "(message! cx (buffer-substring cx (line-start cx (line-at cx (cadr (car (selections cx))))) (line-end cx (line-at cx (cadr (car (selections cx)))))))");
    s.run("n");
    s.run("C-c l");
    let heard = s.heard();
    assert!(
        heard.last().unwrap().starts_with("▾ modified  src/lib.rs"),
        "{heard:?}"
    );
    s.run("n");
    s.run("C-c l");
    assert!(s.heard().last().unwrap().starts_with("▾ added     img.png"));
    s.run("p p");
    s.run("C-c l");
    // Going back from the first file goes round to the last.
    assert!(
        s.heard()
            .last()
            .unwrap()
            .starts_with("▾ added     f102.txt")
    );
    let before = asked.lock().unwrap().len();
    s.run("g");
    s.heard();
    until(&mut s, |_| asked.lock().unwrap().len() > before + 5);
    let text = review(&mut s, "*review: acme/widgets*");
    assert!(text.starts_with("Review:   acme/widgets#7"), "{text}");
}

#[test]
fn at_asks_for_a_number_and_names_the_buffer_by_it() {
    let (url, _) = serve(Mode::Normal);
    let r = repository("forge-number");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.run("@");
    s.run("7 RET");
    let text = review(&mut s, "*review: acme/widgets#7*");
    assert!(
        text.starts_with("Review:   acme/widgets#7  Fix the bug"),
        "{text}"
    );
    // The review is in front, so that its keys work at once.
    assert!(s.text().starts_with("Review:"), "{}", s.text());
}

#[test]
fn a_rate_limit_says_when_to_try_again() {
    let (url, _) = serve(Mode::Limited);
    let r = repository("forge-limit");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    let said = review(&mut s, "*review: acme/widgets*");
    assert!(
        said.contains("GitHub's rate limit is reached: try again in 90 seconds"),
        "{said}"
    );
}

#[test]
fn an_error_never_holds_the_token_even_when_the_server_says_it() {
    let (url, _) = serve(Mode::Echo);
    let r = repository("forge-echo");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    let said = review(&mut s, "*review: acme/widgets*");
    assert!(
        said.contains("GitHub answered 500") && !said.contains(TOKEN) && !said.contains("sekrit"),
        "{said}"
    );
}

#[test]
fn without_a_token_the_error_says_how_to_sign_in_and_nothing_is_asked() {
    let (url, asked) = serve(Mode::Normal);
    let r = repository("forge-signin");
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    // A base that is not this machine is refused whatever the token.
    s.eval("(set! vc-forge-base \"https://example.com\")")
        .unwrap();
    visit(&mut s, &format!("{}/a.txt", r.0.display()), "a\n");
    s.settle();
    s.run("C-x g");
    s.heard();
    s.run("R");
    let said = review(&mut s, "*review: acme/widgets*");
    assert!(
        said.contains("vc-forge-base is for a server on this machine"),
        "{said}"
    );
    assert!(asked.lock().unwrap().is_empty() && url.starts_with("http://127.0.0.1"));
}

#[test]
fn a_remote_that_is_not_a_known_forge_is_refused_plainly() {
    let r = repository("forge-unknown");
    git(
        &r,
        &[
            "remote",
            "set-url",
            "origin",
            "https://git.example.org/acme/widgets.git",
        ],
    );
    let mut s = server_for(&r, "http://127.0.0.1:9");
    s.run("C-x g");
    s.heard();
    s.run("R");
    let said = heard_until(&mut s, "no forge");
    assert!(said.contains("no forge for git.example.org"), "{said}");
    // A setting says what a self-hosted host is, and a GitLab is not yet reviewed.
    s.eval("(set-setting! 'forge-hosts \"git.example.org=gitlab\")")
        .unwrap();
    s.run("R");
    let said = heard_until(&mut s, "GitLab");
    assert!(said.contains("cannot review yet"), "{said}");
}

#[test]
fn the_network_may_not_be_waited_for_in_a_command() {
    let mut s = Server::new();
    let said = s.eval("(forge-review \"/tmp\" \"\" \"\" 1)").unwrap_err();
    assert!(said.contains("call it in a task"), "{said}");
    for call in [
        "(forge-submit \"/tmp\" \"\" \"\" 1 \"approve\" \"c\")",
        "(forge-resolve \"/tmp\" \"\" \"\" \"T\" \"true\")",
        "(forge-viewed \"/tmp\" \"\" \"\" 1 \"a\" \"true\")",
    ] {
        assert!(
            s.eval(call).unwrap_err().contains("call it in a task"),
            "{call}"
        );
    }
}

// R1b: writing a review.

fn goto(s: &mut Server, line: &str) {
    let text = s.text();
    let at = text
        .lines()
        .position(|l| l == line)
        .unwrap_or_else(|| panic!("no line {line:?} in {text}"));
    s.command(
        "probe-to",
        "C-c t",
        &format!("(let ([at (line-start cx {at})]) (select! cx (list (list at at)) 0))"),
    );
    s.run("C-c t");
}

/// Answers the request to read the file the command asked to open, with what it holds.
fn open_asked(s: &mut Server) {
    let (request, path) = s
        .asked
        .iter()
        .rev()
        .find_map(|effect| match effect {
            vyne_core::Effect::ReadFile { request, path } => Some((*request, path.clone())),
            _ => None,
        })
        .expect("a file is asked for");
    s.asked.clear();
    let text = std::fs::read_to_string(&path).unwrap();
    s.send(loaded(request, &path.to_string_lossy(), &text, None));
    s.settle();
}

/// What was sent that changes something on the forge: every POST but GitHub's queries.
fn writes(bodies: &Mutex<Vec<Sent>>) -> Vec<Sent> {
    bodies
        .lock()
        .unwrap()
        .iter()
        .filter(|(method, path, body)| {
            method == "POST" && (path != "/graphql" || body.contains("mutation"))
        })
        .cloned()
        .collect()
}

fn pending_file(r: &Directory) -> std::path::PathBuf {
    r.0.join(".git/vyne/review-acme-widgets-7.json")
}

/// Opens the review and waits for it.
fn reviewing(s: &mut Server) -> String {
    s.run("C-x g");
    s.heard();
    s.run("R");
    review(s, "*review: acme/widgets*")
}

/// Writes a comment, a reply or a summary in the composer that a key has opened.
fn write(s: &mut Server, text: &str) {
    open_asked(s);
    s.enter(A, text);
    s.run("C-c C-c");
}

#[test]
fn comments_and_replies_wait_in_a_file_until_the_review_is_submitted() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-pending");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);

    // A comment on one line, a comment on two, a reply to the thread on the first.
    goto(&mut s, "  + fn b() { 1 }");
    s.run("c");
    write(&mut s, "Use a constant");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("nothing is sent until you submit it"))
    );
    goto(&mut s, "  + fn b() { 1 }");
    s.run("C-SPC C-n C-n c");
    write(&mut s, "These two belong together");
    goto(&mut s, "  + fn b() { 1 }");
    s.run("r");
    write(&mut s, "Agreed");

    // They are drawn above their lines, marked as pending, with the thread's own rows.
    let buffer = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*review: acme/widgets*")
        .unwrap()
        .0;
    let texts: Vec<String> = s
        .editor
        .decorations(buffer)
        .iter()
        .map(|d| d.text.clone())
        .collect();
    for wanted in [
        "  ┃ you · pending",
        "  ┃ Use a constant",
        "  ┃ you · pending · lines 2-3",
        "  ↳ you · pending reply",
        "  ┃ Agreed",
    ] {
        assert!(
            texts.iter().any(|text| text == wanted),
            "{wanted}: {texts:?}"
        );
    }
    // Nothing has gone to the forge, and the file in the git directory holds them.
    assert!(writes(&bodies).is_empty(), "{:?}", writes(&bodies));
    let file = pending_file(&r);
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["head"], "c3");
    assert_eq!(kept["comments"][0]["path"], "src/lib.rs");
    assert_eq!(
        (
            kept["comments"][0]["line"].clone(),
            kept["comments"][0]["side"].clone()
        ),
        (json!(2), json!("RIGHT"))
    );
    assert_eq!(kept["comments"][1]["start_line"], 2);
    assert_eq!(
        (
            kept["comments"][1]["line"].clone(),
            kept["comments"][1]["start_side"].clone()
        ),
        (json!(3), json!("RIGHT"))
    );
    assert_eq!(
        (
            kept["replies"][0]["thread"].clone(),
            kept["replies"][0]["to"].clone()
        ),
        (json!("T1"), json!(101))
    );
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions())
            & 0o077,
        0
    );
    assert!(!std::fs::read_to_string(&file).unwrap().contains(TOKEN));
    drop(s);

    // A new Vyne reads the file back and shows them again; it still sends nothing.
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    let buffer = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*review: acme/widgets*")
        .unwrap()
        .0;
    let texts: Vec<String> = s
        .editor
        .decorations(buffer)
        .iter()
        .map(|d| d.text.clone())
        .collect();
    assert!(
        texts.iter().any(|text| text == "  ┃ Use a constant")
            && texts.iter().any(|text| text == "  ┃ Agreed"),
        "{texts:?}"
    );
    assert!(writes(&bodies).is_empty());

    // Submitting as an approval sends the reply, then one review of the stored commit.
    s.run("s");
    s.run("a");
    write(&mut s, "Ship it");
    let said = heard_until(&mut s, "Submitted");
    assert!(said.contains("Submitted: 2 comments, 1 reply"), "{said}");
    let sent = writes(&bodies);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(
        sent[0].1,
        "/repos/acme/widgets/pulls/7/comments/101/replies"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&sent[0].2).unwrap(),
        json!({"body": "Agreed"})
    );
    assert_eq!(sent[1].1, "/repos/acme/widgets/pulls/7/reviews");
    let review_body: Value = serde_json::from_str(&sent[1].2).unwrap();
    assert_eq!(review_body["commit_id"], "c3");
    assert_eq!(review_body["event"], "APPROVE");
    assert_eq!(review_body["body"], "Ship it");
    assert_eq!(
        review_body["comments"],
        json!([{"path": "src/lib.rs", "line": 2, "side": "RIGHT", "body": "Use a constant"},
               {"path": "src/lib.rs", "line": 3, "side": "RIGHT", "start_line": 2, "start_side": "RIGHT",
                "body": "These two belong together"}])
    );
    // The file is gone and the buffer shows what the forge has, without pending rows.
    assert!(!file.exists());
    let text = review(&mut s, "*review: acme/widgets*");
    assert!(
        text.contains("Note: Submitted: 2 comments, 1 reply"),
        "{text}"
    );
    let buffer = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*review: acme/widgets*")
        .unwrap()
        .0;
    until(&mut s, |s| {
        s.editor
            .decorations(buffer)
            .iter()
            .all(|d| !d.text.contains("pending"))
    });
    // The token went only in the Authorization header.
    assert!(
        bodies
            .lock()
            .unwrap()
            .iter()
            .all(|(_, path, body)| !path.contains(TOKEN) && !body.contains(TOKEN))
    );
}

#[test]
fn a_refused_review_keeps_the_pending_file_and_says_what_the_forge_said() {
    let (url, _, bodies) = serve_with_bodies(Mode::Refusing);
    let r = repository("forge-refused");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn c() {}");
    s.run("c");
    write(&mut s, "Odd");
    let file = pending_file(&r);
    // The pull request has moved since the review began: the stored commit is used.
    let moved = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"head\":\"c3\"", "\"head\":\"deadbeefcafe\"");
    std::fs::write(&file, &moved).unwrap();
    s.run("s");
    s.run("c");
    write(&mut s, "");
    let said = heard_until(&mut s, "Not done");
    assert!(
        said.contains("The review was not sent: GitHub answered 422: Unprocessable Entity; Pull request review thread line must be part of the diff; second reason"),
        "{said}"
    );
    assert!(!said.contains(TOKEN) && !said.contains('\u{1b}'), "{said}");
    let sent = writes(&bodies);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&sent[0].2).unwrap()["commit_id"],
        "deadbeefcafe"
    );
    // The file is as it was but for the summary, which was written as part of submitting.
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let before: Value = serde_json::from_str(&moved).unwrap();
    assert_eq!(
        (&after["comments"], &after["head"]),
        (&before["comments"], &before["head"])
    );
    // The buffer says it, and still shows the comment as pending.
    let text = s.text();
    assert!(
        text.contains("Note: Not done: The review was not sent: GitHub answered 422"),
        "{text}"
    );
    let buffer = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*review: acme/widgets*")
        .unwrap()
        .0;
    assert!(
        s.editor
            .decorations(buffer)
            .iter()
            .any(|d| d.text == "  ┃ Odd")
    );
}

#[test]
fn resolving_and_viewed_ask_first_and_send_graphql_with_variables() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-actions");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn b() { 1 }");
    s.run("x");
    s.run("n o RET");
    assert!(writes(&bodies).is_empty());
    s.run("x");
    s.run("y e s RET");
    heard_until(&mut s, "Thread resolved");
    let sent = writes(&bodies);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let body: Value = serde_json::from_str(&sent[0].2).unwrap();
    assert!(
        body["query"]
            .as_str()
            .unwrap()
            .contains("resolveReviewThread")
            && !body["query"].as_str().unwrap().contains("T1")
    );
    assert_eq!(body["variables"], json!({"id": "T1"}));
    // A resolved thread is reopened.
    review(&mut s, "*review: acme/widgets*");
    goto(&mut s, "  − fn b() {}");
    s.run("x");
    s.run("y e s RET");
    heard_until(&mut s, "Thread reopened");
    let body: Value = serde_json::from_str(&writes(&bodies)[1].2).unwrap();
    assert!(
        body["query"]
            .as_str()
            .unwrap()
            .contains("unresolveReviewThread")
    );
    assert_eq!(body["variables"], json!({"id": "T2"}));

    // A file is marked viewed, or not; the pull request's own id is the variable.
    review(&mut s, "*review: acme/widgets*");
    goto(&mut s, "▾ added     img.png  +0 −0");
    s.run("v");
    heard_until(&mut s, "img.png is marked viewed");
    let body: Value = serde_json::from_str(&writes(&bodies)[2].2).unwrap();
    assert!(body["query"].as_str().unwrap().contains("markFileAsViewed"));
    assert_eq!(
        body["variables"],
        json!({"pr": "PR_node", "path": "img.png"})
    );
    review(&mut s, "*review: acme/widgets*");
    goto(&mut s, "▾ modified  src/lib.rs  +3 −1  viewed");
    s.run("v");
    heard_until(&mut s, "no longer marked viewed");
    let body: Value = serde_json::from_str(&writes(&bodies)[3].2).unwrap();
    assert!(
        body["query"]
            .as_str()
            .unwrap()
            .contains("unmarkFileAsViewed")
    );
    assert_eq!(
        body["variables"],
        json!({"pr": "PR_node", "path": "src/lib.rs"})
    );
    assert!(
        bodies
            .lock()
            .unwrap()
            .iter()
            .all(|(_, path, body)| !path.contains(TOKEN) && !body.contains(TOKEN))
    );
}

#[test]
fn a_comment_needs_a_line_a_pending_one_can_be_removed_and_a_text_is_not_lost_unasked() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-compose");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    // A heading is no place for a comment.
    goto(&mut s, "@@ -1,3 +1,5 @@");
    s.run("c");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("not on a heading"))
    );
    goto(&mut s, "Commits (3)  2 since your last review");
    s.run("c");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("goes on a line of one file's changes"))
    );
    // Giving up an empty composer asks nothing; one with text asks, and no keeps it.
    goto(&mut s, "  − fn b() {}");
    s.run("c");
    open_asked(&mut s);
    s.run("C-c C-k");
    assert!(s.text().starts_with("Review:"), "{}", s.text());
    s.run("c");
    open_asked(&mut s);
    s.enter(A, "half");
    s.run("C-c C-k");
    s.run("n o RET");
    assert!(s.text().starts_with("half"), "{}", s.text());
    s.run("C-c C-k");
    s.run("y e s RET");
    assert!(s.text().starts_with("Review:"), "{}", s.text());
    assert!(!pending_file(&r).exists());
    // An empty comment is not kept; a comment on a removed line is on the old text.
    goto(&mut s, "  − fn b() {}");
    s.run("c");
    open_asked(&mut s);
    s.run("C-c C-c");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("The text is empty"))
    );
    s.enter(A, "Why remove?");
    s.run("C-c C-c");
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(
        (
            kept["comments"][0]["line"].clone(),
            kept["comments"][0]["side"].clone()
        ),
        (json!(2), json!("LEFT"))
    );
    assert!(kept["comments"][0]["start_line"].is_null());
    // d removes it, after asking.
    goto(&mut s, "  − fn b() {}");
    s.run("d");
    s.run("n o RET");
    assert_eq!(
        std::fs::read_to_string(pending_file(&r))
            .unwrap()
            .matches("Why remove?")
            .count(),
        1
    );
    s.run("d");
    s.run("y e s RET");
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(kept["comments"], json!([]));
    assert!(writes(&bodies).is_empty());
    // Nothing to submit says so, and sends nothing.
    s.run("s");
    s.run("c");
    write(&mut s, "");
    let said = heard_until(&mut s, "nothing to submit");
    assert!(said.contains("There is nothing to submit"), "{said}");
    assert!(writes(&bodies).is_empty());
}
