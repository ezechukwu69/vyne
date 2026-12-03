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
    Value::Array(all.into_iter().skip(100 * (page as usize - 1)).take(100).collect())
}

fn answer(method: &str, path: &str, mode: Mode, sent: &str) -> (u16, Vec<(String, String)>, String) {
    let none = Vec::new();
    match mode {
        Mode::Limited => {
            let headers = vec![("x-ratelimit-remaining".to_owned(), "0".to_owned()), ("retry-after".to_owned(), "90".to_owned())];
            return (403, headers, json!({"message": "rate limit"}).to_string());
        }
        Mode::Echo => return (500, none, json!({"message": format!("bad request {sent}")}).to_string()),
        Mode::Normal => {}
    }
    let page = path.split("&page=").nth(1).and_then(|n| n.split('&').next()).and_then(|n| n.parse().ok()).unwrap_or(1);
    let body = match (method, path.split('?').next().unwrap_or("")) {
        ("GET", "/user") => json!({"login": "me"}),
        ("GET", "/repos/acme/widgets/pulls") => json!([{"number": 7}]),
        ("GET", "/repos/acme/widgets/pulls/7") => json!({
            "title": "Fix \u{1b}[31mthe\u{1b}[0m bug", "body": "Line one\nline two", "user": {"login": "alice"},
            "state": "open", "merged": false, "draft": false, "html_url": "https://github.com/acme/widgets/pull/7",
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
        ("POST", "/graphql") => json!({"data": {"repository": {"pullRequest": {"reviewThreads": {
            "pageInfo": {"hasNextPage": false, "endCursor": null},
            "nodes": [
              {"id": "T1", "isResolved": false, "isOutdated": false, "path": "src/lib.rs", "line": 2, "startLine": null,
               "diffSide": "RIGHT", "comments": {"nodes": [
                 {"body": "Please \u{1b}[1mnote\u{1b}[0m this\nsecond line", "createdAt": "2026-12-01T10:00:00Z", "author": {"login": "bob"}},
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
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let kept = Arc::clone(&kept);
            thread::spawn(move || handle(stream, mode, &kept));
        }
    });
    (url, asked)
}

fn handle(mut stream: TcpStream, mode: Mode, asked: &Mutex<Vec<String>>) {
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
        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length: ").map(str::to_owned))
        .and_then(|n| n.trim().parse::<usize>().ok())
        .unwrap_or(0);
    while said.len() < end + length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => said.extend_from_slice(&chunk[..n]),
        }
    }
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or("").to_owned(), first.next().unwrap_or("").to_owned());
    let authorization = head
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with("authorization:"))
        .unwrap_or("")
        .to_owned();
    let accept = head.lines().filter(|line| line.to_ascii_lowercase().starts_with("accept:")).count();
    asked.lock().unwrap().push(format!("{method} {path} [{authorization}] accepts={accept}"));
    let (status, headers, body) = answer(&method, &path, mode, &authorization);
    let mut reply = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n");
    for (name, value) in headers {
        reply.push_str(&format!("{name}: {value}\r\n"));
    }
    reply.push_str(&format!("content-length: {}\r\nconnection: close\r\n\r\n", body.len()));
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn git(directory: &Directory, arguments: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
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
    git(&directory, &["remote", "add", "origin", "git@github.com:acme/widgets.git"]);
    git(&directory, &["config", "branch.feature.remote", "origin"]);
    git(&directory, &["config", "branch.feature.merge", "refs/heads/feature"]);
    directory
}

fn server_for(r: &Directory, url: &str) -> Server {
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    s.eval(&format!("(set! vc-forge-base \"{url}\") (%forge-test-token! \"{TOKEN}\")")).unwrap();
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
    until(s, |s| buffer_text(s, name).is_some_and(|text| !text.starts_with("Reading") && !text.starts_with("Looking")));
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
    assert!(text.contains("Checks:   1 passed, 1 failed, 1 pending"), "{text}");
    assert!(text.contains("  ✓ build\n") && text.contains("  ✗ lint  (failure)\n") && text.contains("  … deploy  (in_progress)\n"), "{text}");
    // The user's last review was of the first commit: two commits since.
    assert!(text.contains("Commits (3)  2 since your last review"), "{text}");
    assert!(text.contains("  c1aaaaa first commit  · alice") && text.contains("  c2bbbbb second  · B"), "{text}");
    assert!(text.contains("Description\n  Line one\n  line two"), "{text}");
    assert!(!text.chars().any(|c| c.is_control() && c != '\n'), "{text:?}");

    // Files, over both pages of the list, and a patch drawn as hunks are.
    assert!(text.contains("▾ modified  src/lib.rs  +3 −1"), "{text}");
    assert!(text.contains("▾ renamed   old.rs -> new.rs  +0 −0"), "{text}");
    assert!(text.contains("(no text changes to show: a binary file, or one too large)"), "{text}");
    assert!(text.contains("▾ added     f102.txt  +1 −0"), "{text}");
    assert!(text.contains("@@ -1,3 +1,5 @@\n    fn a() {}\n  − fn b() {}\n  + fn b() { 1 }\n  + fn c() {}\n  + // red\n    fn d() {}\n"), "{text}");
    // The outdated thread is listed under its file.
    assert!(text.contains("  [outdated] erin: old remark\n"), "{text}");

    // Threads sit above the lines they are on: the open one on the new line 2, the
    // resolved one, folded, on the old line 2.
    let buffer = s.editor.buffers().find(|(_, open)| open.name() == "*review: acme/widgets*").unwrap().0;
    let decorations = s.editor.decorations(buffer).to_vec();
    let line_of = |wanted: &str| lines.iter().position(|line| *line == wanted).unwrap();
    let new_two = line_of("  + fn b() { 1 }");
    let old_two = line_of("  − fn b() {}");
    let on = |line: usize| -> Vec<String> { decorations.iter().filter(|d| d.line == line).map(|d| d.text.clone()).collect() };
    assert_eq!(on(new_two), ["  ┃ bob · 2026-12-01", "  ┃ Please note this", "  ┃ second line", "  ┃ carol · 2026-12-02", "  ┃ ok"]);
    assert_eq!(on(old_two), ["  ✓ resolved · dave: done"]);
    assert_eq!(decorations.len(), 6);
    assert!(decorations.iter().all(|d| !d.text.chars().any(char::is_control)));

    // Only reads were asked, with the token and one Accept header.
    let asked = asked.lock().unwrap();
    assert!(asked.iter().all(|line| line.starts_with("GET ") || line.starts_with("POST /graphql ")), "{asked:?}");
    assert!(asked.iter().all(|line| line.contains(&format!("Bearer {TOKEN}")) && line.ends_with("accepts=1")), "{asked:?}");
    assert!(asked.iter().any(|line| line.contains("page=2")), "{asked:?}");
    assert!(asked.iter().any(|line| line.contains("head=acme%3Afeature")), "{asked:?}");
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
    assert!(heard.last().unwrap().starts_with("▾ modified  src/lib.rs"), "{heard:?}");
    s.run("n");
    s.run("C-c l");
    assert!(s.heard().last().unwrap().starts_with("▾ added     img.png"));
    s.run("p p");
    s.run("C-c l");
    // Going back from the first file goes round to the last.
    assert!(s.heard().last().unwrap().starts_with("▾ added     f102.txt"));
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
    assert!(text.starts_with("Review:   acme/widgets#7  Fix the bug"), "{text}");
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
    assert!(said.contains("GitHub's rate limit is reached: try again in 90 seconds"), "{said}");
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
    assert!(said.contains("GitHub answered 500") && !said.contains(TOKEN) && !said.contains("sekrit"), "{said}");
}

#[test]
fn without_a_token_the_error_says_how_to_sign_in_and_nothing_is_asked() {
    let (url, asked) = serve(Mode::Normal);
    let r = repository("forge-signin");
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    // A base that is not this machine is refused whatever the token.
    s.eval("(set! vc-forge-base \"https://example.com\")").unwrap();
    visit(&mut s, &format!("{}/a.txt", r.0.display()), "a\n");
    s.settle();
    s.run("C-x g");
    s.heard();
    s.run("R");
    let said = review(&mut s, "*review: acme/widgets*");
    assert!(said.contains("vc-forge-base is for a server on this machine"), "{said}");
    assert!(asked.lock().unwrap().is_empty() && url.starts_with("http://127.0.0.1"));
}

#[test]
fn a_remote_that_is_not_a_known_forge_is_refused_plainly() {
    let r = repository("forge-unknown");
    git(&r, &["remote", "set-url", "origin", "https://git.example.org/acme/widgets.git"]);
    let mut s = server_for(&r, "http://127.0.0.1:9");
    s.run("C-x g");
    s.heard();
    s.run("R");
    let said = heard_until(&mut s, "no forge");
    assert!(said.contains("no forge for git.example.org"), "{said}");
    // A setting says what a self-hosted host is, and a GitLab is not yet reviewed.
    s.eval("(set-setting! 'forge-hosts \"git.example.org=gitlab\")").unwrap();
    s.run("R");
    let said = heard_until(&mut s, "GitLab");
    assert!(said.contains("cannot review yet"), "{said}");
}

#[test]
fn the_network_may_not_be_waited_for_in_a_command() {
    let mut s = Server::new();
    let said = s.eval("(forge-review \"/tmp\" \"\" \"\" 1)").unwrap_err();
    assert!(said.contains("call it in a task"), "{said}");
}
