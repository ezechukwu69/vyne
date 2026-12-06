//! Code review on the forge (R1a): the `vc` package's `R` against a GitHub that is a
//! small server on this machine, with canned answers. The keychain and `gh` are never
//! asked: a server on this machine is asked with a token the test gives. No test needs
//! the internet.

use crate::common;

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
    /// A GitLab with a merge request 7 of `acme/team/widgets`, as the tests of R2 read it.
    Lab,
    /// A GitLab that does not accept the token.
    LabUnauthorized,
    /// A GitLab that answers 429 with a time.
    LabLimited,
    /// A GitLab whose errors say what it was sent.
    LabEcho,
    /// A Forgejo with a pull request 7 of `acme/widgets`, as the tests of R3 read it.
    Forge,
    /// A Forgejo that does not accept the token.
    ForgeUnauthorized,
    /// A Forgejo that reads as normal and refuses a review as Gitea does (422).
    ForgeRefusing,
    /// A GitHub as normal, whose pull request has the head commit `HEADS` names for the
    /// server's port, and threads that hold suggestions (R4).
    Suggest,
    /// A GitHub as normal, whose pull request was force-pushed: the commit you reviewed is
    /// not an ancestor of its head.
    Forced,
}

/// The head commit of the pull request of each `Mode::Suggest` server, by its port.
static HEADS: Mutex<Vec<(u16, String)>> = Mutex::new(Vec::new());

const CI_LOG: &str = "2026-12-01T10:00:00.1234567Z Compiling widgets\n2026-12-01T10:00:01.0000000Z \u{1b}[31merror\u{1b}[0m: this `if` has identical blocks\n2026-12-01T10:00:01.0000000Z   --> src/lib.rs:2:5\n2026-12-01T10:00:02.0000000Z warning: unused import\n2026-12-01T10:00:03.0000000Z error: could not compile `widgets`\n";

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
        Mode::Forge => return forgejo(method, path),
        Mode::ForgeUnauthorized => {
            return (
                401,
                none,
                json!({"message": "token is required"}).to_string(),
            );
        }
        Mode::ForgeRefusing if method == "POST" && path.ends_with("/reviews") => {
            let said = json!({"message": "Unprocessable \u{1b}[31mEntity", "errors": ["line is not in the diff"]});
            return (422, none, said.to_string());
        }
        Mode::ForgeRefusing => return forgejo(method, path),
        Mode::Lab => return gitlab(method, path),
        Mode::LabUnauthorized => {
            return (
                401,
                none,
                json!({"message": "401 Unauthorized"}).to_string(),
            );
        }
        Mode::LabLimited => {
            return (
                429,
                vec![("retry-after".to_owned(), "90".to_owned())],
                json!({"message": "Retry later"}).to_string(),
            );
        }
        Mode::LabEcho => {
            return (
                500,
                none,
                json!({"message": format!("bad request {sent}")}).to_string(),
            );
        }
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
        _ => {}
    }
    let page = path
        .split("&page=")
        .nth(1)
        .and_then(|n| n.split('&').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    let body = match (method, path.split('?').next().unwrap_or("")) {
        ("GET", "/user") => json!({"login": "me"}),
        ("POST", "/graphql") if body.contains("pullRequests(") => {
            json!({"data": {"repository": {"pullRequests": {"nodes": [{
                "number": 7, "isDraft": false, "reviewDecision": "REVIEW_REQUIRED",
                "headRefName": "feature", "baseRefName": "main",
                "reviewRequests": {"nodes": [{"requestedReviewer": {"login": "me"}}]},
                "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}}]}}}})
        }
        ("GET", "/repos/acme/widgets/issues") => json!([
            {"number": 88, "title": "Status is \u{1b}[31mslow", "body": "4 s to open.", "state": "open",
             "user": {"login": "ben"}, "labels": [{"name": "bug"}], "assignees": [{"login": "sam"}],
             "updated_at": "2026-12-02T10:00:00Z", "created_at": "2026-12-01T10:00:00Z"},
            {"number": 7, "title": "Fix the bug", "state": "open", "user": {"login": "alice"},
             "pull_request": {}, "updated_at": "2026-12-01T10:00:00Z", "created_at": "2026-12-01T10:00:00Z"}]),
        ("GET", "/repos/acme/widgets/issues/88") => json!(
            {"number": 88, "title": "Status is slow", "body": "4 s to open.", "state": "open",
             "user": {"login": "ben"}, "labels": [{"name": "bug"}], "assignees": [{"login": "sam"}],
             "updated_at": "2026-12-02T10:00:00Z", "created_at": "2026-12-01T10:00:00Z"}),
        ("GET", "/repos/acme/widgets/issues/88/comments") => json!([
            {"user": {"login": "sam"}, "body": "# Seen\nStatus now runs on a task.", "created_at": "2026-12-02T10:00:00Z"}]),
        ("POST", "/repos/acme/widgets/issues/88/comments") => json!({"id": 1}),
        ("GET", "/notifications") => json!([
            {"id": "5", "reason": "review_requested", "unread": true, "updated_at": "2026-12-05T10:00:00Z",
             "repository": {"full_name": "acme/widgets"},
             "subject": {"type": "PullRequest", "title": "Fix the bug", "url": "https://api.github.com/repos/acme/widgets/pulls/7"}},
            {"id": "6", "reason": "mention", "unread": true, "updated_at": "2026-12-05T09:00:00Z",
             "repository": {"full_name": "acme/widgets"},
             "subject": {"type": "Issue", "title": "Status is slow", "url": "https://api.github.com/repos/acme/widgets/issues/88"}}]),
        ("DELETE", "/notifications/threads/5") => json!({}),
        ("POST", "/repos/acme/widgets/pulls") => json!({"number": 9}),
        ("PATCH", "/repos/acme/widgets/issues/88") => json!({}),
        ("PUT", "/repos/acme/widgets/pulls/7/merge") => json!({"merged": true}),
        ("DELETE", "/repos/acme/widgets/git/refs/heads/feature") => json!({}),
        ("GET", "/repos/acme/widgets/pulls") => json!([{"number": 7}]),
        ("GET", "/repos/acme/widgets/pulls/7") => json!({
            "title": "Fix \u{1b}[31mthe\u{1b}[0m bug", "body": "Line one\nline two", "user": {"login": "alice"},
            "state": "open", "merged": false, "draft": false, "html_url": "https://github.com/acme/widgets/pull/7", "node_id": "PR_node",
            "base": {"ref": "main", "sha": "b1"}, "head": {"ref": "feature", "sha": "c3"},
            "labels": [{"name": "m9"}, {"name": "package"}], "requested_reviewers": [{"login": "carol"}],
            "mergeable": true, "mergeable_state": "blocked"}),
        ("GET", "/repos/acme/widgets/commits/c3/check-runs") => json!({"check_runs": [
            {"id": 101, "name": "build", "status": "completed", "conclusion": "success", "html_url": "https://github.com/acme/widgets/runs/101"},
            {"id": 102, "name": "lint", "status": "completed", "conclusion": "failure", "html_url": "https://github.com/acme/widgets/actions/runs/55/job/102"},
            {"id": 103, "name": "deploy", "status": "in_progress", "conclusion": null}]}),
        ("POST", "/repos/acme/widgets/actions/runs/55/rerun-failed-jobs") => {
            return (201, Vec::new(), String::new());
        }
        ("GET", "/repos/acme/widgets/actions/jobs/102/logs") => {
            return (200, Vec::new(), CI_LOG.to_owned());
        }
        ("GET", "/repos/acme/widgets/check-runs/103") => {
            json!({"output": {"title": "Deploy", "summary": "Preview is \u{1b}[1mbuilding\u{1b}[0m", "text": null}})
        }
        ("GET", "/repos/acme/widgets/check-runs/103/annotations") => json!([
            {"annotation_level": "failure", "message": "the preview failed", "path": "src/lib.rs", "start_line": 3}]),
        ("GET", "/repos/acme/widgets/commits/c1aaaaaaaa") => json!({"files": [
            {"filename": "README.md", "status": "added", "additions": 1, "deletions": 0, "patch": "@@ -0,0 +1 @@\n+first"}]}),
        ("GET", "/repos/acme/widgets/commits/c2bbbbbbbb") => json!({"files": [
            {"filename": "src/lib.rs", "status": "modified", "additions": 1, "deletions": 0,
             "patch": "@@ -3,2 +3,3 @@\n fn c() {}\n+fn e() {}\n fn d() {}"}]}),
        ("GET", "/repos/acme/widgets/compare/c1aaaaaaaa...c3") => json!({
            "merge_base_commit": {"sha": if mode == Mode::Forced { "b0" } else { "c1aaaaaaaa" }},
            "files": [{"filename": "src/lib.rs", "status": "modified", "additions": 2, "deletions": 0,
                       "patch": "@@ -4,2 +4,4 @@\n fn d() {}\n+fn f() {}\n+fn g() {}\n x"}]}),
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
        ("POST", "/graphql") if mode == Mode::Suggest => {
            let thread = |id: &str,
                          resolved: bool,
                          outdated: bool,
                          line: Option<u64>,
                          start: Option<u64>,
                          side: &str,
                          author: &str,
                          text: &str| {
                json!({"id": id, "isResolved": resolved, "isOutdated": outdated, "path": "src/lib.rs", "line": line,
                       "startLine": start, "diffSide": side, "comments": {"nodes": [
                         {"databaseId": 1, "body": text, "createdAt": "2026-12-01T10:00:00Z", "author": {"login": author}}]}})
            };
            json!({"data": {"repository": {"pullRequest": {"reviewThreads": {
                "pageInfo": {"hasNextPage": false, "endCursor": null},
                "nodes": [
                  thread("T1", false, false, Some(2), None, "RIGHT", "bob", "Use two:\n```suggestion\nfn b() { 2 }\n```"),
                  thread("T2", false, false, Some(2), None, "LEFT", "dave", "```suggestion\nignored\n```"),
                  thread("T3", false, true, None, None, "RIGHT", "erin", "```suggestion\nold\n```"),
                  thread("T4", false, false, Some(5), Some(4), "RIGHT", "carol", "~~~suggestion\r\n// green\r\nfn d() { }\r\n~~~"),
                  thread("T5", true, false, Some(3), None, "RIGHT", "dave", "```suggestion\nfn c() { 3 }\n```")]}}}}})
        }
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

const LAB: &str = "/projects/acme%2Fteam%2Fwidgets";

/// A GitLab's diffs of the merge request: the same files as GitHub's, as GitLab words them.
fn gitlab_diffs(page: u64) -> Value {
    let all: Vec<Value> = (0..103)
        .map(|i| match i {
            0 => json!({"old_path": "src/lib.rs", "new_path": "src/lib.rs", "new_file": false, "renamed_file": false,
                        "deleted_file": false,
                        "diff": format!("{}\n", PATCH)}),
            1 => json!({"old_path": "img.png", "new_path": "img.png", "new_file": true, "renamed_file": false,
                        "deleted_file": false, "diff": ""}),
            2 => json!({"old_path": "old.rs", "new_path": "new.rs", "new_file": false, "renamed_file": true,
                        "deleted_file": false, "diff": "@@ -1 +1 @@\n-a\n+b\n"}),
            _ => json!({"old_path": format!("f{i}.txt"), "new_path": format!("f{i}.txt"), "new_file": true,
                        "renamed_file": false, "deleted_file": false, "diff": "@@ -0,0 +1 @@\n+x\n"}),
        })
        .collect();
    Value::Array(
        all.into_iter()
            .skip(100 * (page as usize - 1))
            .take(100)
            .collect(),
    )
}

fn position(new: Option<u64>, old: Option<u64>, head: &str, range: Option<(u64, u64)>) -> Value {
    let mut at = json!({"position_type": "text", "base_sha": "b1", "start_sha": "s1", "head_sha": head,
                        "old_path": "src/lib.rs", "new_path": "src/lib.rs", "new_line": new, "old_line": old});
    if let Some((from, to)) = range {
        at["line_range"] = json!({"start": {"type": "new", "new_line": from, "old_line": null},
                                  "end": {"type": "new", "new_line": to, "old_line": null}});
    }
    at
}

fn gitlab(method: &str, path: &str) -> (u16, Vec<(String, String)>, String) {
    if path == "/user" {
        return (200, Vec::new(), json!({"username": "me"}).to_string());
    }
    let page = path
        .split("&page=")
        .nth(1)
        .and_then(|n| n.split('&').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    let route = path
        .split('?')
        .next()
        .unwrap_or("")
        .strip_prefix(LAB)
        .unwrap_or("")
        .to_owned();
    let note = |id: u64,
                who: &str,
                body: &str,
                at: &str,
                position: Value,
                resolvable: bool,
                resolved: bool| {
        json!({"id": id, "author": {"username": who}, "body": body, "created_at": at, "system": false,
               "position": position, "resolvable": resolvable, "resolved": resolved})
    };
    let body = match (method, route.as_str()) {
        ("GET", "/merge_requests") => json!([{"iid": 7}]),
        ("GET", "/merge_requests/7") => json!({
            "iid": 7, "title": "Fix \u{1b}[31mthe\u{1b}[0m bug", "description": "Line one\nline two",
            "author": {"username": "alice"}, "state": "opened", "draft": false, "web_url": "https://gitlab.com/acme/team/widgets/-/merge_requests/7",
            "source_branch": "feature", "target_branch": "main", "sha": "c3",
            "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "c3"}, "head_pipeline": {"id": 55},
            "labels": ["m9"], "reviewers": [{"username": "carol"}, {"username": "bob"}],
            "detailed_merge_status": "ci_must_pass"}),
        ("GET", "/merge_requests/7/approvals") => {
            json!({"approved_by": [{"user": {"username": "bob"}}]})
        }
        ("GET", "/pipelines/55/jobs") => json!([
            {"id": 11, "name": "build", "status": "success", "web_url": "https://gitlab.com/j/11"},
            {"id": 12, "name": "lint", "status": "failed", "web_url": "https://gitlab.com/j/12"},
            {"id": 13, "name": "deploy", "status": "running"}]),
        ("GET", "/jobs/12/trace") => return (200, Vec::new(), CI_LOG.to_owned()),
        ("GET", "/repository/commits/c2bbbbbbbb/diff") => json!([
            {"old_path": "src/lib.rs", "new_path": "src/lib.rs", "new_file": false, "renamed_file": false, "deleted_file": false,
             "diff": "@@ -3,2 +3,3 @@\n fn c() {}\n+fn e() {}\n fn d() {}\n"}]),
        ("GET", "/repository/compare") => json!({"compare_timeout": false, "diffs": [
            {"old_path": "src/lib.rs", "new_path": "src/lib.rs", "new_file": false, "renamed_file": false, "deleted_file": false,
             "diff": "@@ -4,2 +4,4 @@\n fn d() {}\n+fn f() {}\n+fn g() {}\n x\n"}]}),
        ("GET", "/merge_requests/7/commits") => json!([
            {"id": "c3cccccccc", "title": "third", "author_name": "A"},
            {"id": "c2bbbbbbbb", "title": "second", "author_name": "B"},
            {"id": "c1aaaaaaaa", "title": "first commit", "author_name": "A"}]),
        ("GET", "/merge_requests/7/versions") => json!([
            {"created_at": "2026-12-01T00:00:00.000Z", "head_commit_sha": "c3cccccccc"},
            {"created_at": "2026-11-10T00:00:00.000Z", "head_commit_sha": "c2bbbbbbbb"},
            {"created_at": "2026-11-01T00:00:00.000Z", "head_commit_sha": "c1aaaaaaaa"}]),
        ("GET", "/merge_requests/7/diffs") => gitlab_diffs(page),
        ("GET", "/merge_requests/7/discussions") => json!([
            {"id": "d1", "individual_note": false, "notes": [
                note(301, "bob", "Please \u{1b}[1mnote\u{1b}[0m this\nsecond line", "2026-12-01T10:00:00.000Z", position(Some(2), None, "c3", None), true, false),
                note(302, "carol", "ok", "2026-12-02T10:00:00.000Z", position(Some(2), None, "c3", None), true, false)]},
            {"id": "d2", "individual_note": false, "notes": [
                note(303, "bob", "Why this range", "2026-12-01T11:00:00.000Z", position(Some(3), None, "c3", Some((2, 3))), true, false)]},
            {"id": "d3", "individual_note": false, "notes": [
                note(304, "erin", "old remark", "2026-11-01T10:00:00.000Z", position(Some(1), None, "oldhead", None), true, false)]},
            {"id": "d4", "individual_note": true, "notes": [
                note(305, "dave", "General remark\nsecond", "2026-12-02T09:00:00.000Z", Value::Null, false, false)]},
            {"id": "d5", "individual_note": true, "notes": [
                {"id": 306, "author": {"username": "me"}, "body": "added 1 commit", "created_at": "2026-12-01T00:00:00.000Z",
                 "system": true, "resolvable": false}]},
            {"id": "d6", "individual_note": false, "notes": [
                note(307, "dave", "done", "2026-12-01T10:00:00.000Z", position(None, Some(2), "c3", None), true, true)]},
            {"id": "d7", "individual_note": true, "notes": [
                note(308, "me", "earlier", "2026-11-20T10:00:00.000Z", Value::Null, false, false)]}]),
        ("POST", "/merge_requests/7/discussions") => json!({"id": "new"}),
        ("POST", "/merge_requests/7/notes") => json!({"id": 9}),
        ("POST", "/merge_requests/7/approve") => json!({}),
        // Not approved by you.
        ("POST", "/merge_requests/7/unapprove") => {
            return (
                404,
                Vec::new(),
                json!({"message": "404 Not Found"}).to_string(),
            );
        }
        ("POST", r) if r.starts_with("/merge_requests/7/discussions/") && r.ends_with("/notes") => {
            json!({"id": 11})
        }
        ("PUT", r) if r.starts_with("/merge_requests/7/discussions/") => json!({}),
        _ => return (404, Vec::new(), "{}".to_owned()),
    };
    (200, Vec::new(), body.to_string())
}

const FORGE: &str = "/repos/acme/widgets";

/// The files of the pull request as Gitea lists them, fifty a page, with no patches.
fn forgejo_files(page: u64) -> Value {
    let all: Vec<Value> = (0..103)
        .map(|i| match i {
            0 => json!({"filename": "src/lib.rs", "status": "modified", "additions": 3, "deletions": 1}),
            1 => json!({"filename": "img.png", "status": "added", "additions": 0, "deletions": 0}),
            2 => json!({"filename": "new.rs", "previous_filename": "old.rs", "status": "renamed", "additions": 1, "deletions": 1}),
            _ => json!({"filename": format!("f{i}.txt"), "status": "added", "additions": 1, "deletions": 0}),
        })
        .collect();
    Value::Array(
        all.into_iter()
            .skip(50 * (page as usize - 1))
            .take(50)
            .collect(),
    )
}

/// The `.diff` of the pull request, as git writes it.
fn forgejo_diff() -> String {
    let mut diff = format!(
        "diff --git a/src/lib.rs b/src/lib.rs\nindex 1..2 100644\n--- a/src/lib.rs\n+++ b/src/lib.rs\n{PATCH}\n"
    );
    diff.push_str("diff --git a/img.png b/img.png\nnew file mode 100644\nindex 0..1\nBinary files /dev/null and b/img.png differ\n");
    diff.push_str("diff --git a/old.rs b/new.rs\nsimilarity index 50%\nrename from old.rs\nrename to new.rs\n--- a/old.rs\n+++ b/new.rs\n@@ -1 +1 @@\n-a\n+b\n");
    for i in 3..103 {
        diff.push_str(&format!("diff --git a/f{i}.txt b/f{i}.txt\nnew file mode 100644\n--- /dev/null\n+++ b/f{i}.txt\n@@ -0,0 +1 @@\n+x\n"));
    }
    diff
}

fn forgejo(method: &str, path: &str) -> (u16, Vec<(String, String)>, String) {
    let page = path
        .split("&page=")
        .nth(1)
        .and_then(|n| n.split('&').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    let route = path
        .split('?')
        .next()
        .unwrap_or("")
        .strip_prefix(FORGE)
        .unwrap_or(path)
        .to_owned();
    let comment = |id: u64,
                   who: &str,
                   body: &str,
                   at: &str,
                   new: u64,
                   old: u64,
                   commit: &str,
                   resolver: Value| {
        json!({"id": id, "user": {"login": who}, "body": body, "created_at": at, "path": "src/lib.rs",
               "position": new, "original_position": old, "commit_id": commit, "resolver": resolver})
    };
    let mut headers = Vec::new();
    let body = match (method, route.as_str()) {
        ("GET", "/user") => json!({"login": "me"}),
        // The pull request from a fork has the branch's name too, and is not this one.
        ("GET", "/pulls") if page == 1 => json!([
            {"number": 3, "head": {"ref": "other", "repo": {"full_name": "acme/widgets"}}},
            {"number": 8, "head": {"ref": "feature", "repo": {"full_name": "someone/widgets"}}},
            {"number": 7, "head": {"ref": "feature", "repo": {"full_name": "Acme/Widgets"}}}]),
        ("GET", "/pulls") => json!([]),
        ("GET", "/pulls/7") => json!({
            "title": "Fix \u{1b}[31mthe\u{1b}[0m bug", "body": "Line one\nline two", "user": {"login": "alice"},
            "state": "open", "merged": false, "html_url": "https://codeberg.org/acme/widgets/pulls/7", "merge_base": "m0",
            "base": {"ref": "main", "sha": "b1"}, "head": {"ref": "feature", "sha": "c3cccccccc"},
            "labels": [{"name": "m9"}], "requested_reviewers": [{"login": "carol"}], "mergeable": false}),
        ("GET", "/commits/c3cccccccc/status") => json!({"state": "failure", "statuses": [
            {"context": "build", "status": "success"}, {"context": "lint", "status": "failure", "target_url": "https://ci.example.org/lint"},
            {"context": "deploy", "status": "pending"}]}),
        ("GET", "/git/commits/c2bbbbbbbb.diff") => {
            return (200, Vec::new(), "diff --git a/src/lib.rs b/src/lib.rs\nindex 1..2 100644\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -3,2 +3,3 @@\n fn c() {}\n+fn e() {}\n fn d() {}\n".to_owned());
        }
        // Newest first, as git lists them; the screen counts from the oldest.
        ("GET", "/pulls/7/commits") if page == 1 => json!([
            {"sha": "c3cccccccc", "commit": {"message": "third", "author": {"name": "A"}}, "author": {"login": "alice"}},
            {"sha": "c2bbbbbbbb", "commit": {"message": "second", "author": {"name": "B"}}, "author": null},
            {"sha": "c1aaaaaaaa", "commit": {"message": "first commit\n\nbody", "author": {"name": "A"}}, "author": {"login": "alice"}}]),
        ("GET", "/pulls/7/commits") => json!([]),
        ("GET", "/pulls/7/reviews") if page == 1 => json!([
            {"id": 11, "user": {"login": "bob"}, "state": "COMMENT", "commit_id": "c3cccccccc", "comments_count": 3,
             "body": "Overall \u{1b}[1mlooks\u{1b}[0m fine\nsecond", "submitted_at": "2026-12-02T09:00:00Z"},
            {"id": 12, "user": {"login": "me"}, "state": "COMMENT", "commit_id": "c2bbbbbbbb", "comments_count": 0, "body": ""},
            {"id": 13, "user": {"login": "erin"}, "state": "APPROVED", "commit_id": "c1aaaaaaaa", "comments_count": 1, "body": ""},
            {"id": 14, "user": {"login": "me"}, "state": "PENDING", "commit_id": "c3cccccccc", "comments_count": 0, "body": ""}]),
        ("GET", "/pulls/7/reviews") => json!([]),
        ("GET", "/pulls/7/reviews/11/comments") => json!([
            comment(
                101,
                "bob",
                "Please \u{1b}[1mnote\u{1b}[0m this\nsecond line",
                "2026-12-01T10:00:00Z",
                2,
                0,
                "c3cccccccc",
                Value::Null
            ),
            comment(
                103,
                "carol",
                "ok",
                "2026-12-02T10:00:00Z",
                2,
                0,
                "c3cccccccc",
                Value::Null
            ),
            comment(
                104,
                "dave",
                "done",
                "2026-12-01T11:00:00Z",
                0,
                2,
                "c3cccccccc",
                json!({"login": "bob"})
            )
        ]),
        ("GET", "/pulls/7/reviews/13/comments") => json!([comment(
            105,
            "erin",
            "old remark",
            "2026-11-01T10:00:00Z",
            0,
            0,
            "c1aaaaaaaa",
            Value::Null
        )]),
        ("GET", "/pulls/7/files") => {
            headers.push(("x-total-count".to_owned(), "103".to_owned()));
            forgejo_files(page)
        }
        ("GET", "/pulls/7.diff") => return (200, headers, forgejo_diff()),
        ("POST", "/pulls/7/reviews") => json!({"id": 99}),
        ("POST", "/issues/7/comments") => json!({"id": 98}),
        _ => return (404, Vec::new(), "{}".to_owned()),
    };
    (200, headers, body.to_string())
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
    let (method, mut path) = (
        first.next().unwrap_or("").to_owned(),
        first.next().unwrap_or("").to_owned(),
    );
    let head_of = HEADS
        .lock()
        .unwrap()
        .iter()
        .find(|(port, _)| Some(*port) == stream.local_addr().ok().map(|a| a.port()))
        .map(|(_, sha)| sha.clone());
    if let (Mode::Suggest, Some(sha)) = (mode, &head_of) {
        path = path.replace(sha.as_str(), "c3");
    }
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
    let (status, headers, mut body) = answer(&method, &path, mode, &authorization, &sent);
    if let (Mode::Suggest, Some(sha)) = (mode, &head_of) {
        body = body.replace("\"sha\":\"c3\"", &format!("\"sha\":\"{sha}\""));
    }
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
    repository_of(test, "git@github.com:acme/widgets.git")
}

/// The same, with a remote of GitLab's, whose owner is a group and a subgroup.
fn gitlab_repository(test: &str) -> Directory {
    repository_of(test, "git@gitlab.com:acme/team/widgets.git")
}

/// The same, with a remote of Codeberg's (a Forgejo).
fn forgejo_repository(test: &str) -> Directory {
    repository_of(test, "git@codeberg.org:acme/widgets.git")
}

fn repository_of(test: &str, remote: &str) -> Directory {
    let directory = Directory::with(test, &[]);
    git(&directory, &["init", "-q", "-b", "feature"]);
    std::fs::write(directory.0.join("a.txt"), "a\n").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-q", "-m", "first"]);
    git(&directory, &["remote", "add", "origin", remote]);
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
    // The buffer of the pull request's number, or while that is not known (or when the
    // pull request cannot be read) the one that stands in for it, named by the repository.
    let ready = |s: &Server| {
        s.editor.buffers().find_map(|(_, open)| {
            let text = open.buffer().text().to_string();
            (open.name().starts_with("*vc-diff: ")
                && !text.starts_with("Reading")
                && !text.starts_with("Looking"))
            .then(|| (open.name().to_owned(), text))
        })
    };
    until(s, |s| ready(s).is_some());
    let (found, text) = ready(s).unwrap();
    // A review found by its branch opens beside the window it was asked in (a task's command
    // never takes the keyboard to a buffer), so the keyboard is given to it.
    if found == name && s.text() != text {
        s.run("C-x o");
    }
    text
}

/// Opens the details of the review with RET, and returns its text then.
fn with_details(s: &mut Server, name: &str) -> String {
    goto(s, "▸ details");
    s.run("RET");
    buffer_text(s, name).unwrap()
}

/// Puts the cursor at one line of the review and the region's mark at another, as C-SPC and
/// C-n do, whatever is between them.
fn region(s: &mut Server, from: &str, to: &str) {
    goto(s, from);
    let text = s.text();
    let at = |wanted: &str| text.lines().position(|l| bare(l) == wanted).unwrap();
    let down = at(to) - at(from);
    s.run("C-SPC");
    s.run(&vec!["C-n"; down].join(" "));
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

/// A header line with its runs of spaces made one: the right end is set at the window's edge.
fn squeezed(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn review_shows_the_header_the_files_and_the_threads_on_their_lines() {
    let (url, asked) = serve(Mode::Normal);
    let r = repository("forge-review");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    let text = review(&mut s, "*vc-diff: #7*");
    let lines: Vec<&str> = text.lines().collect();

    // The header: an escape in the title is gone, and so is every control character.
    assert_eq!(
        squeezed(lines[0]),
        "#7 Fix the bug open GitHub github.com/acme/widgets",
        "{text}"
    );
    assert_eq!(
        squeezed(lines[1]),
        "feature → main by A alice 103 files · +103 −1 ✓ 1 ✗ 1 lint ● 1 running · can't merge yet C checks",
        "{text}"
    );
    assert_eq!(lines[2], "▸ details", "{text}");
    assert!(!text.contains("Line one"), "{text}");
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{text:?}"
    );

    // Files, over both pages of the list, and a patch drawn as hunks are.
    assert!(
        text.contains("▾ src/lib.rs  ✓ viewed · 3 threads\n"),
        "{text}"
    );
    assert!(text.contains("▾ img.png  ○ not viewed\n"), "{text}");
    assert!(text.contains("▾ old.rs → new.rs  ○ not viewed\n"), "{text}");
    assert!(
        text.contains("(no text changes to show: a binary file, or one too large)"),
        "{text}"
    );
    assert!(text.contains("▾ f102.txt  ○ not viewed\n"), "{text}");
    assert!(
        text.contains("@@ -1,3 +1,5 @@\n   1    fn a() {}\n   2  − fn b() {}\n"),
        "{text}"
    );
    // The outdated thread is listed under its file heading, in the thread format.
    let heading = lines
        .iter()
        .position(|l| l.starts_with("▾ src/lib.rs"))
        .unwrap();
    assert!(
        lines[heading + 1].starts_with("  ┃ E erin  on an earlier push · outdated"),
        "{text}"
    );
    assert_eq!(lines[heading + 2], "  ┃   old remark", "{text}");

    // Threads are lines of the buffer, under the line they are on: the open one under the
    // new line 2, the resolved one, folded to a line, under the old line 2.
    let at = |wanted: &str| lines.iter().position(|line| bare(line) == wanted).unwrap();
    let old_two = at("  − fn b() {}");
    assert_eq!(
        lines[old_two + 1],
        "  ▸ ✓ Resolved · dave on line 2 · 1 comment  RET opens",
        "{text}"
    );
    let new_two = at("  + fn b() { 1 }");
    assert!(
        lines[new_two + 1].starts_with("  ┃ B bob  on line 2 · "),
        "{text}"
    );
    assert_eq!(lines[new_two + 2], "  ┃   Please note this");
    assert_eq!(lines[new_two + 3], "  ┃   second line");
    assert!(
        lines[new_two + 4].starts_with("  ┃   ↳ C carol  "),
        "{text}"
    );
    assert_eq!(lines[new_two + 5], "  ┃       ok");
    assert_eq!(lines[new_two + 6], "   3  + fn c() {}");
    // No decorations are left: everything is in the text.
    let buffer = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*vc-diff: #7*")
        .unwrap()
        .0;
    assert!(s.editor.decorations(buffer).is_empty());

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
    review(&mut s, "*vc-diff: #7*");
    s.command("probe-line", "C-c l", "(message! cx (buffer-substring cx (line-start cx (line-at cx (cadr (car (selections cx))))) (line-end cx (line-at cx (cadr (car (selections cx)))))))");
    s.run("]");
    s.run("C-c l");
    let heard = s.heard();
    assert!(
        heard.last().unwrap().starts_with("▾ src/lib.rs"),
        "{heard:?}"
    );
    s.run("]");
    s.run("C-c l");
    assert!(s.heard().last().unwrap().starts_with("▾ img.png"));
    s.run("[ [");
    s.run("C-c l");
    // Going back from the first file goes round to the last.
    assert!(s.heard().last().unwrap().starts_with("▾ f102.txt"));
    let before = asked.lock().unwrap().len();
    s.run("g");
    s.heard();
    until(&mut s, |_| asked.lock().unwrap().len() > before + 5);
    let text = review(&mut s, "*vc-diff: #7*");
    assert!(text.starts_with("#7  Fix the bug"), "{text}");
}

#[test]
fn at_asks_for_a_number_and_names_the_buffer_by_it() {
    let (url, _) = serve(Mode::Normal);
    let r = repository("forge-number");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.run("@");
    s.run("7 RET");
    let text = review(&mut s, "*vc-diff: #7*");
    assert!(text.starts_with("#7  Fix the bug"), "{text}");
    // The review is in front, so that its keys work at once.
    assert!(s.text().starts_with("#7"), "{}", s.text());
}

#[test]
fn a_rate_limit_says_when_to_try_again() {
    let (url, _) = serve(Mode::Limited);
    let r = repository("forge-limit");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    let said = review(&mut s, "*vc-diff: #7*");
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
    let said = review(&mut s, "*vc-diff: #7*");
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
    let said = review(&mut s, "*vc-diff: #7*");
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
    // A setting says what a self-hosted host is; a word that is no forge is refused.
    s.eval("(set-setting! 'forge-hosts \"git.example.org=svn\")")
        .unwrap();
    s.run("R");
    let said = heard_until(&mut s, "svn");
    assert!(
        said.contains("use github, gitlab, forgejo or gitea"),
        "{said}"
    );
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

/// A drawn line without the number that leads it: the tests name lines by their text.
fn bare(line: &str) -> &str {
    let lead: String = line.chars().take(4).collect();
    let numbered = lead.chars().all(|c| c == ' ' || c.is_ascii_digit())
        && lead.chars().any(|c| c.is_ascii_digit());
    match line.get(4..) {
        Some(rest) if numbered && rest.starts_with("  ") => rest,
        _ => line,
    }
}

fn goto(s: &mut Server, line: &str) {
    let text = s.text();
    let at = text
        .lines()
        .position(|l| bare(l) == line)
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
    review(s, "*vc-diff: #7*")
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
    s.run("C-SPC C-n C-n C-n C-n C-n C-n C-n C-n C-n c");
    write(&mut s, "These two belong together");
    goto(&mut s, "  + fn b() { 1 }");
    s.run("r");
    write(&mut s, "Agreed");

    // They are lines of the review under their lines, marked as pending: the reply in the
    // thread, the comment after it, the comment on two lines under the second.
    let text = buffer_text(&s, "*vc-diff: #7*").unwrap();
    let wanted = "  ┃   ↳ Y you  pending\n  ┃       Agreed\n  ┃ Y you  on line 2 · pending\n  ┃   Use a constant\n   3  + fn c() {}\n  ┃ Y you  on lines 2–3 · pending\n  ┃   These two belong together\n";
    assert!(text.contains(wanted), "{wanted}: {text}");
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
    let text = buffer_text(&s, "*vc-diff: #7*").unwrap();
    assert!(
        text.contains("  ┃   Use a constant\n") && text.contains("  ┃       Agreed\n"),
        "{text}"
    );
    assert!(writes(&bodies).is_empty());

    // The submit screen says what is going and sends nothing; the summary is written there.
    s.run("C-c C-s");
    let screen = buffer_text(&s, "*vc-review: #7*").unwrap();
    assert!(
        screen.contains(
            "Pending:       2 comments and 1 reply in your pending review, not yet seen by others\n"
        ) && screen.contains("▾ Pending comments (3)\n")
            && screen.contains("  lib.rs:2  Use a constant\n")
            && screen.contains("  lib.rs:2–3  These two belong together\n")
            && screen.contains("  reply  Agreed\n")
            && screen.contains(
                "Sent to GitHub only when you choose c, a or x. A draft is kept if sending fails."
            ),
        "{screen}"
    );
    assert!(writes(&bodies).is_empty());
    s.run("e");
    open_asked(&mut s);
    s.enter(A, "Ship it");
    s.run("C-c C-c");
    assert!(
        buffer_text(&s, "*vc-review: #7*")
            .unwrap()
            .contains("▾ Summary message (e writes it)\n  Ship it\n")
    );
    assert!(writes(&bodies).is_empty());
    // Approving sends the reply, then one review of the stored commit.
    s.run("a");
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
    let text = review(&mut s, "*vc-diff: #7*");
    assert!(
        text.contains("Note: Submitted: 2 comments, 1 reply"),
        "{text}"
    );
    until(&mut s, |s| {
        buffer_text(s, "*vc-diff: #7*").is_some_and(|text| !text.contains("pending"))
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
    s.run("C-c C-s");
    s.run("c");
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
    // The file is as it was.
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
    until(&mut s, |s| {
        buffer_text(s, "*vc-diff: #7*").is_some_and(|text| text.contains("  ┃   Odd\n"))
    });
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
    review(&mut s, "*vc-diff: #7*");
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
    review(&mut s, "*vc-diff: #7*");
    goto(&mut s, "▾ img.png  ○ not viewed");
    s.run("v");
    heard_until(&mut s, "img.png is marked viewed");
    let body: Value = serde_json::from_str(&writes(&bodies)[2].2).unwrap();
    assert!(body["query"].as_str().unwrap().contains("markFileAsViewed"));
    assert_eq!(
        body["variables"],
        json!({"pr": "PR_node", "path": "img.png"})
    );
    review(&mut s, "*vc-diff: #7*");
    goto(&mut s, "▾ src/lib.rs  ✓ viewed · 3 threads");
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
    goto(&mut s, "▸ details");
    s.run("c");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("goes on a line of one file's changes"))
    );
    // A thread's own lines are no place for a comment either: r replies there.
    goto(&mut s, "  ┃   Please note this");
    s.run("c");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("not on a thread: r replies to one"))
    );
    // Cancelling asks nothing and adds nothing; what was written comes back at the same place.
    goto(&mut s, "  − fn b() {}");
    s.run("c");
    open_asked(&mut s);
    s.run("C-c C-k");
    assert!(s.text().starts_with("#7"), "{}", s.text());
    s.run("c");
    open_asked(&mut s);
    s.enter(A, "half");
    s.run("C-c C-k");
    assert!(s.text().starts_with("#7"), "{}", s.text());
    assert!(!pending_file(&r).exists());
    // The text is on disk too, so that a restart finds it.
    let drafts = std::fs::read_to_string(r.0.join(".git/vyne/forge/drafts.json")).unwrap();
    assert!(drafts.contains("half"), "{drafts}");
    s.run("c");
    open_asked(&mut s);
    assert!(s.text().contains("\n\nhalf"), "{}", s.text());
    s.run("C-c C-c");
    assert!(
        !std::fs::read_to_string(r.0.join(".git/vyne/forge/drafts.json"))
            .unwrap()
            .contains("half")
    );
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(
        (
            kept["comments"][0]["line"].clone(),
            kept["comments"][0]["side"].clone(),
            kept["comments"][0]["body"].clone()
        ),
        (json!(2), json!("LEFT"), json!("half"))
    );
    assert!(kept["comments"][0]["start_line"].is_null());
    // An empty comment is not kept, and a comment cancelled elsewhere does not come back here.
    goto(&mut s, "    fn a() {}");
    s.run("c");
    open_asked(&mut s);
    assert!(!s.text().contains("half"), "{}", s.text());
    s.run("C-c C-c");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("The text is empty"))
    );
    s.run("C-c C-k");
    // d removes a pending comment, after asking, from any line of it.
    goto(&mut s, "  ┃   half");
    s.run("d");
    s.run("n o RET");
    assert_eq!(
        std::fs::read_to_string(pending_file(&r))
            .unwrap()
            .matches("half")
            .count(),
        1
    );
    s.run("d");
    s.run("y e s RET");
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(kept["comments"], json!([]));
    assert!(writes(&bodies).is_empty());
    // Nothing to submit says so, and sends nothing.
    s.run("C-c C-s");
    s.run("c");
    let said = heard_until(&mut s, "nothing to submit");
    assert!(said.contains("There is nothing to submit"), "{said}");
    assert!(writes(&bodies).is_empty());
}

// R2: the same screens against a GitLab, whose project is `acme/team/widgets`.

const LAB_NAME: &str = "*vc-diff: !7*";
const LAB_BASE: &str = "/projects/acme%2Fteam%2Fwidgets/merge_requests/7";

fn lab_pending(r: &Directory) -> std::path::PathBuf {
    r.0.join(".git/vyne/review-acme_team-widgets-7.json")
}

fn lab_reviewing(s: &mut Server) -> String {
    s.run("C-x g");
    s.heard();
    s.run("R");
    review(s, LAB_NAME)
}

/// What was sent that is no read.
fn lab_writes(bodies: &Mutex<Vec<Sent>>) -> Vec<Sent> {
    bodies
        .lock()
        .unwrap()
        .iter()
        .filter(|(method, _, _)| method != "GET")
        .cloned()
        .collect()
}

fn json_of(sent: &Sent) -> Value {
    serde_json::from_str(&sent.2).unwrap()
}

#[test]
fn a_gitlab_merge_request_is_read_into_the_same_screen() {
    let (url, asked) = serve(Mode::Lab);
    let r = gitlab_repository("forge-lab-review");
    let mut s = server_for(&r, &url);
    let text = lab_reviewing(&mut s);
    let lines: Vec<&str> = text.lines().collect();

    assert_eq!(
        squeezed(lines[0]),
        "!7 Fix the bug open GitLab gitlab.com/acme/team/widgets",
        "{text}"
    );
    // Checks are the jobs of the pipeline: failed is a failure, running is pending.
    assert_eq!(
        squeezed(lines[1]),
        "feature → main by A alice 103 files · +104 −2 ✓ 1 ✗ 1 lint ● 1 running · can't merge yet C checks",
        "{text}"
    );
    assert_eq!(lines[2], "▸ details", "{text}");
    let details = with_details(&mut s, LAB_NAME);
    assert!(
        squeezed(&details).contains("Checks ✓ 1 ✗ 1 lint ● 1 running"),
        "{details}"
    );
    // Commits are oldest first, though GitLab lists the newest first; the version that was
    // current at your last note ends at the second commit, so one is since.
    assert!(
        details.contains("  Commits (3) · 1 since your last review"),
        "{details}"
    );
    let first = details
        .find("    c1aaaaa first commit  · A")
        .unwrap_or_else(|| panic!("{details}"));
    assert!(
        first < details.find("    c3ccccc third  · A").unwrap(),
        "{details}"
    );
    assert!(
        details.contains("  Description\n    Line one\n    line two"),
        "{details}"
    );
    let text = details;
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{text:?}"
    );

    // Files over both pages of /diffs; the patch drawn as hunks are.
    assert!(
        text.contains("▾ src/lib.rs  ○ not viewed · 4 threads\n"),
        "{text}"
    );
    assert!(
        text.contains("▾ img.png  ○ not viewed\n") && text.contains("(no text changes to show"),
        "{text}"
    );
    assert!(text.contains("▾ old.rs → new.rs  ○ not viewed"), "{text}");
    assert!(text.contains("▾ f102.txt  ○ not viewed"), "{text}");
    assert!(
        text.contains("@@ -1,3 +1,5 @@\n   1    fn a() {}\n   2  − fn b() {}\n"),
        "{text}"
    );
    // An outdated thread is listed under its file; a general discussion under the header,
    // and a system note is not shown.
    assert!(
        text.contains("  ┃ E erin  on line 1 of an earlier push · outdated"),
        "{text}"
    );
    assert!(
        text.contains("Discussion\n  ┃ D dave  ")
            && text.contains("  ┃   General remark\n  ┃   second\n  ┃ M me  ")
            && text.contains("  ┃   earlier\n"),
        "{text}"
    );
    assert!(!text.contains("added 1 commit"), "{text}");

    // A line thread, a thread on a range (under its last line) and a resolved one on the old text.
    let line_of = |wanted: &str| lines.iter().position(|line| bare(line) == wanted).unwrap();
    let one = line_of("  + fn b() { 1 }");
    assert!(
        lines[one + 1].starts_with("  ┃ B bob  on line 2 · "),
        "{text}"
    );
    assert_eq!(lines[one + 2], "  ┃   Please note this");
    assert_eq!(lines[one + 5], "  ┃       ok");
    let two = line_of("  + fn c() {}");
    assert!(
        lines[two + 1].starts_with("  ┃ B bob  on lines 2–3 · "),
        "{text}"
    );
    assert_eq!(lines[two + 2], "  ┃   Why this range");
    assert_eq!(
        lines[line_of("  − fn b() {}") + 1],
        "  ▸ ✓ Resolved · dave on line 2 · 1 comment  RET opens"
    );

    // Only reads, with the token as a bearer, in a project named by its encoded path.
    let asked = asked.lock().unwrap();
    assert!(
        asked.iter().all(|line| line.starts_with("GET ")
            && line.contains(&format!("[authorization: Bearer {TOKEN}]"))),
        "{asked:?}"
    );
    assert!(
        asked.iter().any(|line| line.contains("page=2")),
        "{asked:?}"
    );
    assert!(
        asked.iter().any(|line| line.contains(
            "/projects/acme%2Fteam%2Fwidgets/merge_requests?state=opened&source_branch=feature"
        )),
        "{asked:?}"
    );
    assert!(
        asked
            .iter()
            .any(|line| line.contains(&format!("GET {LAB_BASE}/discussions?"))),
        "{asked:?}"
    );
}

#[test]
fn a_gitlab_review_waits_in_a_file_then_goes_discussion_by_discussion() {
    let (url, _, bodies) = serve_with_bodies(Mode::Lab);
    let r = gitlab_repository("forge-lab-submit");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    goto(&mut s, "  + fn b() { 1 }");
    s.run("c");
    write(&mut s, "Use a constant");
    region(&mut s, "  + fn b() { 1 }", "  + // red");
    s.run("c");
    write(&mut s, "These two belong together");
    goto(&mut s, "  + fn b() { 1 }");
    s.run("r");
    write(&mut s, "Agreed");
    // A general discussion is replied to too, from any line of it.
    goto(&mut s, "  ┃   General remark");
    s.run("r");
    write(&mut s, "Noted");
    assert!(lab_writes(&bodies).is_empty());
    // The file holds the commits the review began on, for the positions.
    let file = lab_pending(&r);
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        (&kept["head"], &kept["base"], &kept["start"]),
        (&json!("c3"), &json!("b1"), &json!("s1"))
    );
    drop(s);

    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    assert!(
        buffer_text(&s, LAB_NAME)
            .unwrap()
            .contains("  ┃   Use a constant\n")
    );
    // GitLab's screen says merge request, a draft review, and that there is no request changes.
    s.run("C-c C-s");
    let screen = buffer_text(&s, "*vc-review: !7*").unwrap();
    assert!(
        screen.contains("Merge request: !7  Fix the bug\n")
            && screen.contains("in your draft review, not yet seen by others")
            && screen.contains("only when you choose c, a or u. GitLab has no \"request changes\""),
        "{screen}"
    );
    s.run("e");
    write(&mut s, "Ship it");
    s.run("a");
    let said = heard_until(&mut s, "Submitted");
    assert!(said.contains("Submitted: 2 comments, 2 replies"), "{said}");
    let sent = lab_writes(&bodies);
    assert_eq!(sent.len(), 6, "{sent:?}");
    // Replies first, to their discussions.
    assert_eq!(
        (sent[0].0.as_str(), sent[0].1.as_str()),
        ("POST", format!("{LAB_BASE}/discussions/d1/notes").as_str())
    );
    assert_eq!(json_of(&sent[0]), json!({"body": "Agreed"}));
    assert_eq!(sent[1].1, format!("{LAB_BASE}/discussions/d4/notes"));
    assert_eq!(json_of(&sent[1]), json!({"body": "Noted"}));
    // Then each comment as a discussion with its position, on the stored commits.
    assert_eq!(sent[2].1, format!("{LAB_BASE}/discussions"));
    assert_eq!(
        json_of(&sent[2]),
        json!({"body": "Use a constant", "position": {
            "position_type": "text", "base_sha": "b1", "start_sha": "s1", "head_sha": "c3",
            "old_path": "src/lib.rs", "new_path": "src/lib.rs", "new_line": 2}})
    );
    let range = json_of(&sent[3])["position"].clone();
    assert_eq!(
        (range["new_line"].clone(), range.get("old_line").cloned()),
        (json!(3), None)
    );
    let (start, end) = (&range["line_range"]["start"], &range["line_range"]["end"]);
    assert_eq!(
        (
            start["type"].clone(),
            start["new_line"].clone(),
            end["new_line"].clone()
        ),
        (json!("new"), json!(2), json!(3))
    );
    let code = start["line_code"].as_str().unwrap();
    assert!(
        code.ends_with("_3_2")
            && code.len() == 40 + 4
            && code[..40].chars().all(|c| c.is_ascii_hexdigit()),
        "{code}"
    );
    assert!(end["line_code"].as_str().unwrap().ends_with("_3_3"));
    // Then the summary as a note, and the approval of the stored commit.
    assert_eq!(
        (sent[4].1.as_str(), json_of(&sent[4])),
        (
            format!("{LAB_BASE}/notes").as_str(),
            json!({"body": "Ship it"})
        )
    );
    assert_eq!(
        (sent[5].1.as_str(), json_of(&sent[5])),
        (format!("{LAB_BASE}/approve").as_str(), json!({"sha": "c3"}))
    );
    assert!(!file.exists());
    assert!(
        bodies
            .lock()
            .unwrap()
            .iter()
            .all(|(_, path, body)| !path.contains(TOKEN) && !body.contains(TOKEN))
    );
}

#[test]
fn on_gitlab_request_changes_is_a_note_and_an_unapproval_and_needs_a_summary() {
    let (url, _, bodies) = serve_with_bodies(Mode::Lab);
    let r = gitlab_repository("forge-lab-changes");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    goto(&mut s, "  + fn c() {}");
    s.run("c");
    write(&mut s, "Odd");
    // x is not GitLab's; u without a summary is refused, and nothing is sent.
    s.run("C-c C-s");
    s.run("x");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("GitLab has no request changes"))
    );
    s.run("u");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("GitLab has no request-changes state"))
    );
    assert!(lab_writes(&bodies).is_empty());
    s.run("e");
    write(&mut s, "Please fix");
    s.run("u");
    let said = heard_until(&mut s, "Submitted");
    assert!(said.contains("Submitted: 1 comment, 0 replies"), "{said}");
    // The 404 of the unapproval, as you had not approved, is no failure.
    let sent = lab_writes(&bodies);
    let paths: Vec<&str> = sent.iter().map(|one| one.1.as_str()).collect();
    assert_eq!(
        paths,
        [
            format!("{LAB_BASE}/discussions"),
            format!("{LAB_BASE}/notes"),
            format!("{LAB_BASE}/unapprove")
        ]
    );
    assert_eq!(json_of(&sent[1]), json!({"body": "Please fix"}));
    assert!(!lab_pending(&r).exists());

    // A comment of only a summary is a note, and neither approves nor unapproves.
    review(&mut s, LAB_NAME);
    s.run("C-c C-s");
    s.run("e");
    write(&mut s, "Just a note");
    s.run("c");
    heard_until(&mut s, "Submitted: 0 comments, 0 replies");
    let sent = lab_writes(&bodies);
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert_eq!(sent[3].1, format!("{LAB_BASE}/notes"));
}

#[test]
fn on_gitlab_a_thread_is_resolved_with_a_put() {
    let (url, _, bodies) = serve_with_bodies(Mode::Lab);
    let r = gitlab_repository("forge-lab-resolve");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    goto(&mut s, "  + fn b() { 1 }");
    s.run("x");
    s.run("y e s RET");
    heard_until(&mut s, "Thread resolved");
    let sent = lab_writes(&bodies);
    assert_eq!(
        (sent[0].0.as_str(), sent[0].1.as_str()),
        ("PUT", format!("{LAB_BASE}/discussions/d1").as_str())
    );
    assert_eq!(json_of(&sent[0]), json!({"resolved": true}));
    review(&mut s, LAB_NAME);
    goto(&mut s, "  − fn b() {}");
    s.run("x");
    s.run("y e s RET");
    heard_until(&mut s, "Thread reopened");
    let sent = lab_writes(&bodies);
    assert_eq!(sent[1].1, format!("{LAB_BASE}/discussions/d6"));
    assert_eq!(json_of(&sent[1]), json!({"resolved": false}));
}

#[test]
fn on_gitlab_viewed_files_are_kept_by_vyne_and_nothing_is_sent() {
    let (url, _, bodies) = serve_with_bodies(Mode::Lab);
    let r = gitlab_repository("forge-lab-viewed");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    goto(&mut s, "▾ img.png  ○ not viewed");
    s.run("v");
    let said = heard_until(&mut s, "img.png is marked viewed");
    assert!(said.contains("GitLab keeps no viewed files"), "{said}");
    until(&mut s, |s| {
        buffer_text(s, LAB_NAME).is_some_and(|text| text.contains("▾ img.png  ✓ viewed\n"))
    });
    assert!(lab_writes(&bodies).is_empty());
    let kept: Value = serde_json::from_slice(&std::fs::read(lab_pending(&r)).unwrap()).unwrap();
    assert_eq!(
        (kept["viewed"].clone(), kept["comments"].clone()),
        (json!(["img.png"]), json!([]))
    );
    drop(s);

    // It is remembered by a new Vyne, and survives submitting a review.
    let mut s = server_for(&r, &url);
    let text = lab_reviewing(&mut s);
    assert!(text.contains("▾ img.png  ✓ viewed\n"), "{text}");
    goto(&mut s, "  + fn c() {}");
    s.run("c");
    write(&mut s, "Odd");
    s.run("C-c C-s");
    s.run("e");
    write(&mut s, "Summary");
    s.run("c");
    heard_until(&mut s, "Submitted: 1 comment");
    let kept: Value = serde_json::from_slice(&std::fs::read(lab_pending(&r)).unwrap()).unwrap();
    assert_eq!(
        (kept["viewed"].clone(), kept["comments"].clone()),
        (json!(["img.png"]), json!([]))
    );
    // Marking it not viewed takes it out, and with nothing else the file goes.
    review(&mut s, LAB_NAME);
    goto(&mut s, "▾ img.png  ✓ viewed");
    s.run("v");
    heard_until(&mut s, "no longer marked viewed");
    assert!(!lab_pending(&r).exists());
    assert!(
        lab_writes(&bodies)
            .iter()
            .all(|(_, path, _)| !path.contains("viewed"))
    );
}

#[test]
fn gitlab_errors_are_plain_and_hold_no_token() {
    for (mode, wanted) in [
        (
            Mode::LabUnauthorized,
            "GitLab did not accept the token: sign in again (glab auth login --hostname gitlab.com)",
        ),
        (
            Mode::LabLimited,
            "GitLab's rate limit is reached: try again in 90 seconds",
        ),
        (
            Mode::LabEcho,
            "GitLab answered 500: bad request authorization: Bearer [redacted]",
        ),
    ] {
        let (url, _) = serve(mode);
        let r = gitlab_repository("forge-lab-errors");
        let mut s = server_for(&r, &url);
        let said = lab_reviewing(&mut s);
        assert!(said.contains(wanted), "{said}");
        assert!(!said.contains(TOKEN) && !said.contains("sekrit"), "{said}");
    }
}

// R3: the same screens against a Forgejo (Codeberg), whose API v1 is Gitea's.

const FG_NAME: &str = "*vc-diff: #7*";

#[test]
fn a_forgejo_pull_request_is_read_into_the_same_screen() {
    let (url, asked) = serve(Mode::Forge);
    let r = forgejo_repository("forge-fg-review");
    let mut s = server_for(&r, &url);
    let text = reviewing(&mut s);
    let lines: Vec<&str> = text.lines().collect();

    assert_eq!(
        squeezed(lines[0]),
        "#7 Fix the bug open Forgejo codeberg.org/acme/widgets",
        "{text}"
    );
    // The commit statuses are the checks.
    assert!(
        squeezed(lines[1]).starts_with("feature → main by A alice ")
            && squeezed(lines[1]).ends_with("✓ 1 ✗ 1 lint ● 1 running · can't merge yet C checks"),
        "{text}"
    );
    let text = with_details(&mut s, FG_NAME);
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        squeezed(&text).contains("Checks ✓ 1 ✗ 1 lint ● 1 running"),
        "{text}"
    );
    // Newest first in the API, oldest first on the screen; your review was of the second.
    assert!(
        text.contains("  Commits (3) · 1 since your last review"),
        "{text}"
    );
    let first = text
        .find("    c1aaaaa first commit  · alice")
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        first < text.find("    c3ccccc third  · alice").unwrap(),
        "{text}"
    );
    assert!(
        text.contains("  Description\n    Line one\n    line two"),
        "{text}"
    );
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{text:?}"
    );

    // Files over three pages of fifty; the patches come from the one `.diff`.
    assert!(
        text.contains("▾ src/lib.rs  ○ not viewed · 3 threads\n"),
        "{text}"
    );
    assert!(
        text.contains("▾ img.png  ○ not viewed\n") && text.contains("(no text changes to show"),
        "{text}"
    );
    assert!(text.contains("▾ old.rs → new.rs  ○ not viewed"), "{text}");
    assert!(text.contains("▾ f102.txt  ○ not viewed"), "{text}");
    assert!(
        text.contains("@@ -1,3 +1,5 @@\n   1    fn a() {}\n   2  − fn b() {}\n"),
        "{text}"
    );
    assert!(
        text.contains("@@ -1 +1 @@\n   1  − a\n   1  + b\n"),
        "{text}"
    );
    // An outdated comment is listed under its file; a review's own text is a discussion.
    assert!(
        text.contains("  ┃ E erin  on an earlier push · outdated"),
        "{text}"
    );
    assert!(
        text.contains("Discussion\n  ┃ B bob  ")
            && text.contains("  ┃   Overall looks fine\n  ┃   second\n"),
        "{text}"
    );

    // Two comments on a line are a thread; one with a resolver is resolved, on the old text.
    let line_of = |wanted: &str| lines.iter().position(|line| bare(line) == wanted).unwrap();
    let one = line_of("  + fn b() { 1 }");
    assert!(
        lines[one + 1].starts_with("  ┃ B bob  on line 2 · "),
        "{text}"
    );
    assert_eq!(lines[one + 5], "  ┃       ok");
    assert_eq!(
        lines[line_of("  − fn b() {}") + 1],
        "  ▸ ✓ Resolved · dave on line 2 · 1 comment  RET opens"
    );

    // Only reads, with the token as `token`; the fork's pull request was not taken.
    let asked = asked.lock().unwrap();
    assert!(
        asked.iter().all(|line| line.starts_with("GET ")
            && line.contains(&format!("[authorization: token {TOKEN}]"))),
        "{asked:?}"
    );
    assert!(
        asked.iter().all(|line| line.ends_with("accepts=1")),
        "{asked:?}"
    );
    for wanted in [
        "GET /repos/acme/widgets/pulls?state=open&limit=50&page=2 ",
        "/pulls/7/files?limit=50&page=3 ",
        "GET /repos/acme/widgets/pulls/7.diff ",
        "/pulls/7/reviews/11/comments ",
        "/pulls/7/reviews/13/comments ",
    ] {
        assert!(
            asked.iter().any(|line| line.contains(wanted)),
            "{wanted}: {asked:?}"
        );
    }
    // A review with no comments is not asked for them, and the files stop at the count.
    assert!(
        !asked
            .iter()
            .any(|line| line.contains("/reviews/12/") || line.contains("/reviews/14/")),
        "{asked:?}"
    );
    assert!(
        !asked
            .iter()
            .any(|line| line.contains("/pulls/7/files?limit=50&page=4")),
        "{asked:?}"
    );
}

#[test]
fn a_forgejo_review_waits_in_a_file_then_goes_as_one_review_of_the_stored_commit() {
    let (url, _, bodies) = serve_with_bodies(Mode::Forge);
    let r = forgejo_repository("forge-fg-submit");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn b() { 1 }");
    s.run("c");
    write(&mut s, "Use a constant");
    region(&mut s, "  + fn b() { 1 }", "  + // red");
    s.run("c");
    write(&mut s, "These two belong together");
    goto(&mut s, "  − fn b() {}");
    s.run("c");
    write(&mut s, "Why removed");
    goto(&mut s, "  + fn b() { 1 }");
    s.run("r");
    write(&mut s, "Agreed");
    goto(&mut s, "  ┃   Overall looks fine");
    s.run("r");
    write(&mut s, "Noted");
    // Nothing is sent while composing.
    assert!(lab_writes(&bodies).is_empty());
    let file = pending_file(&r);
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["head"], "c3cccccccc");
    drop(s);

    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    s.run("C-c C-s");
    s.run("e");
    write(&mut s, "Ship it");
    s.run("a");
    let said = heard_until(&mut s, "Submitted");
    assert!(said.contains("Submitted: 3 comments, 2 replies"), "{said}");
    let sent = lab_writes(&bodies);
    assert_eq!(sent.len(), 2, "{sent:?}");
    // A reply to a review's text goes to the conversation; the rest is one review.
    assert_eq!(
        (sent[0].0.as_str(), sent[0].1.as_str()),
        ("POST", format!("{FORGE}/issues/7/comments").as_str())
    );
    assert_eq!(json_of(&sent[0]), json!({"body": "Noted"}));
    assert_eq!(sent[1].1, format!("{FORGE}/pulls/7/reviews"));
    // A reply is a comment on the thread's line; a range goes on its last line, said first;
    // the old text is `old_position`.
    assert_eq!(
        json_of(&sent[1]),
        json!({"commit_id": "c3cccccccc", "event": "APPROVED", "body": "Ship it", "comments": [
            {"path": "src/lib.rs", "body": "Agreed", "new_position": 2},
            {"path": "src/lib.rs", "body": "Use a constant", "new_position": 2},
            {"path": "src/lib.rs", "body": "(lines 2 to 3)\nThese two belong together", "new_position": 3},
            {"path": "src/lib.rs", "body": "Why removed", "old_position": 2}]})
    );
    assert!(!file.exists());
    assert!(
        bodies
            .lock()
            .unwrap()
            .iter()
            .all(|(_, path, body)| !path.contains(TOKEN) && !body.contains(TOKEN))
    );
}

#[test]
fn on_forgejo_request_changes_and_comment_are_events_of_the_review() {
    let (url, _, bodies) = serve_with_bodies(Mode::Forge);
    let r = forgejo_repository("forge-fg-events");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn c() {}");
    s.run("c");
    write(&mut s, "Odd");
    s.run("C-c C-s");
    s.run("e");
    write(&mut s, "Please fix");
    s.run("x");
    heard_until(&mut s, "Submitted: 1 comment, 0 replies");
    review(&mut s, FG_NAME);
    s.run("C-c C-s");
    s.run("e");
    write(&mut s, "Just a note");
    s.run("c");
    heard_until(&mut s, "Submitted: 0 comments, 0 replies");
    let sent = lab_writes(&bodies);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(
        json_of(&sent[0]),
        json!({"commit_id": "c3cccccccc", "event": "REQUEST_CHANGES", "body": "Please fix",
               "comments": [{"path": "src/lib.rs", "body": "Odd", "new_position": 3}]})
    );
    assert_eq!(
        json_of(&sent[1]),
        json!({"commit_id": "c3cccccccc", "event": "COMMENT", "body": "Just a note", "comments": []})
    );
}

#[test]
fn on_forgejo_resolving_is_refused_plainly_and_nothing_is_sent() {
    let (url, _, bodies) = serve_with_bodies(Mode::Forge);
    let r = forgejo_repository("forge-fg-resolve");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn b() { 1 }");
    s.run("x");
    let said = heard_until(&mut s, "no way to resolve");
    assert!(
        said.contains("Forgejo's API has no way to resolve a conversation"),
        "{said}"
    );
    assert!(lab_writes(&bodies).is_empty());
}

#[test]
fn on_forgejo_viewed_files_are_kept_by_vyne_and_nothing_is_sent() {
    let (url, _, bodies) = serve_with_bodies(Mode::Forge);
    let r = forgejo_repository("forge-fg-viewed");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "▾ img.png  ○ not viewed");
    s.run("v");
    let said = heard_until(&mut s, "img.png is marked viewed");
    assert!(said.contains("Forgejo keeps no viewed files"), "{said}");
    until(&mut s, |s| {
        buffer_text(s, FG_NAME).is_some_and(|text| text.contains("▾ img.png  ✓ viewed\n"))
    });
    assert!(lab_writes(&bodies).is_empty());
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(kept["viewed"], json!(["img.png"]));
    drop(s);
    // A new Vyne remembers it.
    let mut s = server_for(&r, &url);
    let text = reviewing(&mut s);
    assert!(text.contains("▾ img.png  ✓ viewed\n"), "{text}");
}

#[test]
fn forgejo_errors_are_plain_and_hold_no_token() {
    for (mode, wanted) in [
        (
            Mode::ForgeUnauthorized,
            "Forgejo did not accept the token: sign in again (tea login add, or keep a new token in the keychain: service vyne-forge, account codeberg.org)",
        ),
        (
            Mode::Limited,
            "Forgejo's rate limit is reached: try again in 90 seconds",
        ),
        (
            Mode::Echo,
            "Forgejo answered 500: bad request authorization: token [redacted]",
        ),
    ] {
        let (url, _) = serve(mode);
        let r = forgejo_repository("forge-fg-errors");
        let mut s = server_for(&r, &url);
        let said = reviewing(&mut s);
        assert!(said.contains(wanted), "{said}");
        assert!(!said.contains(TOKEN) && !said.contains("sekrit"), "{said}");
    }
}

#[test]
fn a_refused_forgejo_review_keeps_the_file_and_says_what_the_forge_said() {
    let (url, _, bodies) = serve_with_bodies(Mode::ForgeRefusing);
    let r = forgejo_repository("forge-fg-refused");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn c() {}");
    s.run("c");
    write(&mut s, "Odd");
    s.run("C-c C-s");
    s.run("c");
    let said = heard_until(&mut s, "Not done");
    assert!(said.contains("The review was not sent: Forgejo answered 422: Unprocessable Entity; line is not in the diff"), "{said}");
    assert!(!said.contains(TOKEN) && !said.contains('\u{1b}'), "{said}");
    assert_eq!(lab_writes(&bodies).len(), 1);
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(kept["comments"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_forgejo_host_named_in_the_setting_is_reviewed_too() {
    let (url, _) = serve(Mode::Forge);
    let r = repository_of(
        "forge-fg-setting",
        "https://git.example.org/acme/widgets.git",
    );
    let mut s = server_for(&r, &url);
    s.eval("(set-setting! 'forge-hosts \"git.example.org=gitea\")")
        .unwrap();
    s.run("C-x g");
    s.heard();
    s.run("R");
    let text = review(&mut s, FG_NAME);
    assert!(text.starts_with("#7  Fix the bug"), "{text}");
}

// R4: suggestions.

const LIB: &str = "fn a() {}\nfn b() { 1 }\nfn c() {}\n// red\nfn d() {}\n";

/// A repository of the pull request of `Mode::Suggest`: its branch is checked out, with
/// the file the pull request changes, and the server is told the commit that is its head.
fn suggest_repository(test: &str) -> (Directory, Server, Arc<Mutex<Vec<Sent>>>) {
    let (url, _, bodies) = serve_with_bodies(Mode::Suggest);
    let r = repository(test);
    std::fs::create_dir_all(r.0.join("src")).unwrap();
    std::fs::write(r.0.join("src/lib.rs"), LIB).unwrap();
    git(&r, &["add", "."]);
    git(&r, &["commit", "-q", "-m", "the pull request"]);
    let head = head_of(&r);
    let port: u16 = url.rsplit(':').next().unwrap().parse().unwrap();
    HEADS.lock().unwrap().push((port, head));
    let s = server_for(&r, &url);
    (r, s, bodies)
}

fn head_of(r: &Directory) -> String {
    let said = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(&r.0)
        .output()
        .unwrap();
    String::from_utf8_lossy(&said.stdout).trim().to_owned()
}

fn git_said(r: &Directory, arguments: &[&str]) -> String {
    let said = Command::new("git")
        .args(arguments)
        .current_dir(&r.0)
        .output()
        .unwrap();
    String::from_utf8_lossy(&said.stdout).into_owned()
}

fn lib_of(r: &Directory) -> String {
    std::fs::read_to_string(r.0.join("src/lib.rs")).unwrap()
}

#[test]
fn a_thread_with_a_suggestion_says_so_and_a_applies_it_to_the_file_and_opens_the_commit() {
    let (r, mut s, bodies) = suggest_repository("forge-suggest-apply");
    reviewing(&mut s);
    let text = buffer_text(&s, "*vc-diff: #7*").unwrap();
    // Marked: the open ones on the new text, the resolved one in its folded line; not the
    // outdated one nor the one on the old text.
    assert_eq!(
        text.matches("  ┃ ⇢ suggestion · line 2 · a applies it · B adds it to the batch\n")
            .count(),
        1,
        "{text}"
    );
    assert_eq!(
        text.matches("  ┃ ⇢ suggestion · lines 4–5 · a applies it · B adds it to the batch\n")
            .count(),
        1,
        "{text}"
    );
    assert!(
        text.contains(
            "  ▸ ✓ Resolved · dave on line 3 · 1 comment · suggestion, line 3  RET opens\n"
        ),
        "{text}"
    );
    assert_eq!(
        text.matches("suggestion ·").count() + text.matches("· suggestion,").count(),
        3,
        "{text}"
    );

    // a on a line with no thread says so.
    goto(&mut s, "  + fn c() {}");
    s.run("a");
    // (T5 is on this line, and resolved: a still applies a thread asked for by name.)
    assert!(lib_of(&r).contains("fn c() { 3 }"), "{}", lib_of(&r));
    open_asked(&mut s);
    let message = s.text();
    assert!(
        message.starts_with(
            "Apply suggestions from code review\n\nSuggested by:\n- dave: src/lib.rs, line 3\n"
        ),
        "{message}"
    );
    assert!(git_said(&r, &["diff", "--cached", "--name-only"]).contains("src/lib.rs"));
    // Nothing went to the forge, and nothing was committed.
    assert!(writes(&bodies).is_empty(), "{:?}", writes(&bodies));
    assert_eq!(git_said(&r, &["rev-list", "--count", "HEAD"]).trim(), "2");
}

#[test]
fn big_a_applies_every_open_suggestion_bottom_up_in_one_message_and_refuses_what_does_not_fit() {
    let (r, mut s, bodies) = suggest_repository("forge-suggest-all");
    reviewing(&mut s);
    s.run("A");
    open_asked(&mut s);
    // T1 on line 2 and T4 on lines 4-5 (CRLF in the block, LF in the file); T5 is resolved,
    // T3 outdated and T2 on the old text.
    assert_eq!(
        lib_of(&r),
        "fn a() {}\nfn b() { 2 }\nfn c() {}\n// green\nfn d() { }\n"
    );
    let message = s.text();
    assert!(
        message.contains("- bob: src/lib.rs, line 2\n- carol: src/lib.rs, lines 4-5\n"),
        "{message}"
    );
    assert_eq!(message.matches("src/lib.rs").count(), 2, "{message}");
    assert!(writes(&bodies).is_empty());
    // Leaving the message goes back to the review; a second A is refused: the file has
    // staged changes now, and nothing more is written.
    s.run("C-c C-k");
    s.heard();
    let before = lib_of(&r);
    s.run("A");
    let said = s.heard().join(" | ");
    assert!(said.contains("changes of your own"), "{said}");
    assert_eq!(lib_of(&r), before);
}

#[test]
fn nothing_is_applied_when_head_is_not_the_pull_requests_or_the_file_has_your_changes() {
    let (r, mut s, _) = suggest_repository("forge-suggest-refused");
    reviewing(&mut s);
    // Another commit on the branch: HEAD is not the head of the pull request.
    std::fs::write(r.0.join("a.txt"), "b\n").unwrap();
    git(&r, &["commit", "-q", "-am", "later"]);
    goto(&mut s, "  + fn b() { 1 }");
    s.run("a");
    let said = s.heard().join(" | ");
    assert!(said.contains("not at the pull request's head"), "{said}");
    assert_eq!(lib_of(&r), LIB);
    assert!(git_said(&r, &["diff", "--cached", "--name-only"]).is_empty());
    git(&r, &["reset", "-q", "--hard", "HEAD~1"]);

    // Your own unsaved-to-Git change to the file.
    std::fs::write(r.0.join("src/lib.rs"), format!("{LIB}// mine\n")).unwrap();
    s.run("a");
    let said = s.heard().join(" | ");
    assert!(said.contains("changes of your own"), "{said}");
    assert_eq!(lib_of(&r), format!("{LIB}// mine\n"));
    git(&r, &["checkout", "--", "src/lib.rs"]);

    // The line is not what the review shows: the file was changed in a commit, yet HEAD
    // is still the head the server names only when it is the same commit, so tamper with
    // the diff's text by asking on a thread of the outdated kind.
    goto(&mut s, "  ┃   ```suggestion");
    s.run("a");
    let said = s.heard().join(" | ");
    assert!(said.contains("no suggestion to apply"), "{said}");
    assert_eq!(lib_of(&r), LIB);
}

#[test]
fn s_puts_the_lines_in_a_fence_to_edit_and_adding_it_sends_nothing() {
    let (r, mut s, bodies) = suggest_repository("forge-suggest-write");
    reviewing(&mut s);
    // Not on a removed line nor a heading.
    goto(&mut s, "  − fn b() {}");
    s.run("S");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("not on removed lines"))
    );
    goto(&mut s, "@@ -1,3 +1,5 @@");
    s.run("S");
    assert!(s.heard().iter().any(|said| said.contains("headings")));
    // A range that holds a removed line is refused too.
    region(&mut s, "    fn a() {}", "  + fn b() { 1 }");
    s.run("S");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("not on removed lines"))
    );
    s.run("C-g");
    assert!(!pending_file(&r).exists());

    goto(&mut s, "  + fn b() { 1 }");
    s.run("S");
    open_asked(&mut s);
    let composer = s.text();
    assert!(
        composer
            .starts_with("# Suggestion · src/lib.rs line 2 · goes into your pending review on #7")
            && composer.ends_with("```suggestion\nfn b() { 1 }\n```\n"),
        "{composer}"
    );
    assert!(
        composer.contains("GitHub shows it with an Apply suggestion button"),
        "{composer}"
    );
    // A line that starts with # inside a fence is kept; one outside it is a comment.
    s.enter(A, "```\n# kept\n```\n");
    s.run("C-c C-c");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("nothing is sent until you submit it"))
    );
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(
        kept["comments"][0]["body"],
        "```\n# kept\n```\n```suggestion\nfn b() { 1 }\n```"
    );
    assert_eq!(
        (
            kept["comments"][0]["line"].clone(),
            kept["comments"][0]["side"].clone()
        ),
        (json!(2), json!("RIGHT"))
    );
    assert!(writes(&bodies).is_empty(), "{:?}", writes(&bodies));
    assert_eq!(lib_of(&r), LIB);
}

#[test]
fn on_gitlab_a_range_gets_the_fence_that_counts_lines_above_the_last() {
    let (url, _, bodies) = serve_with_bodies(Mode::Lab);
    let r = gitlab_repository("forge-lab-suggest");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    region(&mut s, "  + fn b() { 1 }", "  + // red");
    s.run("S");
    open_asked(&mut s);
    let composer = s.text();
    assert!(
        composer.starts_with(
            "# Suggestion · src/lib.rs lines 2–3 · goes into your pending review on !7"
        ),
        "{composer}"
    );
    assert!(
        composer.ends_with("```suggestion:-1+0\nfn b() { 1 }\nfn c() {}\n```\n"),
        "{composer}"
    );
    assert!(
        composer.contains("GitLab shows it with an Apply suggestion button"),
        "{composer}"
    );
    s.run("C-c C-c");
    s.run("g");
    // One line is -0+0.
    goto(&mut s, "  + fn c() {}");
    s.run("S");
    open_asked(&mut s);
    assert!(
        s.text().ends_with("```suggestion:-0+0\nfn c() {}\n```\n"),
        "{}",
        s.text()
    );
    s.run("C-c C-k");
    s.heard();
    let kept: Value = serde_json::from_slice(&std::fs::read(lab_pending(&r)).unwrap()).unwrap();
    // Anchored on the range's last line, from its first.
    assert_eq!(
        (
            kept["comments"][0]["line"].clone(),
            kept["comments"][0]["start_line"].clone()
        ),
        (json!(3), json!(2))
    );
    assert!(
        kept["comments"][0]["body"]
            .as_str()
            .unwrap()
            .starts_with("```suggestion:-1+0\n")
    );
    assert!(lab_writes(&bodies).is_empty(), "{:?}", lab_writes(&bodies));
}

#[test]
fn on_forgejo_the_composer_says_it_cannot_be_applied_there() {
    let (url, _) = serve(Mode::Forge);
    let r = forgejo_repository("forge-fg-suggest");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn b() { 1 }");
    s.run("S");
    open_asked(&mut s);
    let composer = s.text();
    assert!(
        composer.ends_with("```suggestion\nfn b() { 1 }\n```\n"),
        "{composer}"
    );
    assert!(
        composer.contains("Forgejo cannot apply suggestions: this shows there as a block of code."),
        "{composer}"
    );
}

// D2a: the review as the canvas draws it.

/// The line the cursor is on, said back.
fn probe_line(s: &mut Server) -> String {
    s.command("probe-line", "C-c l", "(message! cx (buffer-substring cx (line-start cx (line-at cx (cadr (car (selections cx))))) (line-end cx (line-at cx (cadr (car (selections cx)))))))");
    s.heard();
    s.run("C-c l");
    s.heard().pop().unwrap_or_default()
}

#[test]
fn ret_folds_and_opens_threads_and_files_and_h_hides_the_resolved_ones() {
    let (url, _, _) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-fold");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    let name = "*vc-diff: #7*";
    // A resolved thread is one line until it is opened; RET or TAB on any line of it shuts it.
    let fold = "  ▸ ✓ Resolved · dave on line 2 · 1 comment  RET opens";
    goto(&mut s, fold);
    s.run("RET");
    let text = buffer_text(&s, name).unwrap();
    assert!(
        text.contains("  ▾ ✓ Resolved · dave on line 2 · 1 comment\n  ┃ D dave  on line 2 · "),
        "{text}"
    );
    assert!(text.contains("  ┃   done\n"), "{text}");
    goto(&mut s, "  ┃   done");
    s.run("TAB");
    assert!(
        buffer_text(&s, name)
            .unwrap()
            .contains(&format!("{fold}\n"))
    );
    // An open thread folds too, and opens again.
    goto(&mut s, "  ┃   Please note this");
    s.run("RET");
    let text = buffer_text(&s, name).unwrap();
    assert!(
        text.contains("  ▸ Open · bob on line 2 · 2 comments  RET opens\n")
            && !text.contains("Please note this"),
        "{text}"
    );
    goto(&mut s, "  ▸ Open · bob on line 2 · 2 comments  RET opens");
    s.run("RET");
    assert!(buffer_text(&s, name).unwrap().contains("Please note this"));
    // RET on a line of changes says what it opens.
    goto(&mut s, "  + fn c() {}");
    s.run("RET");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("RET opens a thread"))
    );
    // h hides the resolved threads, and shows them again.
    s.run("h");
    let text = buffer_text(&s, name).unwrap();
    assert!(
        !text.contains("Resolved") && text.contains("Please note this"),
        "{text}"
    );
    s.run("h");
    assert!(buffer_text(&s, name).unwrap().contains(fold));
    // A file's heading folds its changes away, and the details open on RET.
    goto(&mut s, "▾ src/lib.rs  ✓ viewed · 3 threads");
    s.run("TAB");
    let text = buffer_text(&s, name).unwrap();
    assert!(
        text.contains("▸ src/lib.rs  ✓ viewed · 3 threads\n\n") && !text.contains("fn a() {}"),
        "{text}"
    );
    s.run("RET");
    assert!(buffer_text(&s, name).unwrap().contains("fn a() {}"));
    assert!(with_details(&mut s, name).contains("  Description\n    Line one\n"));
}

#[test]
fn n_and_p_go_between_threads_and_r_and_big_r_work_on_any_line_of_one() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-threads");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    s.run("n");
    assert!(probe_line(&mut s).starts_with("  ┃ E erin  on an earlier push"));
    s.run("n");
    assert_eq!(
        probe_line(&mut s),
        "  ▸ ✓ Resolved · dave on line 2 · 1 comment  RET opens"
    );
    s.run("n");
    assert!(probe_line(&mut s).starts_with("  ┃ B bob  on line 2"));
    s.run("n");
    assert!(probe_line(&mut s).starts_with("  ┃ E erin"), "going round");
    s.run("p");
    assert!(probe_line(&mut s).starts_with("  ┃ B bob  on line 2"));
    // R resolves from a reply's own line, as r replies from it.
    goto(&mut s, "  ┃       ok");
    s.run("R");
    s.run("y e s RET");
    heard_until(&mut s, "Thread resolved");
    let sent = writes(&bodies);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        serde_json::from_str::<Value>(&sent[0].2).unwrap()["variables"],
        json!({"id": "T1"})
    );
    review(&mut s, "*vc-diff: #7*");
    goto(&mut s, "  ┃   Please note this");
    s.run("r");
    open_asked(&mut s);
    assert!(
        s.text()
            .contains("# Reply to bob on src/lib.rs line 2 · goes into your pending review on #7"),
        "{}",
        s.text()
    );
    s.run("C-c C-k");
}

#[test]
fn the_mode_line_counts_what_is_pending_viewed_and_open() {
    let (url, _, _) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-segments");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    s.command("probe-seg", "C-c s", "(message! cx (string-append (or (vc-review-pending-segment cx) \"-\") \" | \" (or (vc-review-viewed-segment cx) \"-\") \" | \" (or (vc-review-threads-segment cx) \"-\")))");
    s.heard();
    s.run("C-c s");
    assert_eq!(
        s.heard().pop().unwrap(),
        "- | viewed 1/103 | 1 open · 1 resolved · 1 outdated"
    );
    goto(&mut s, "  + fn c() {}");
    s.run("c");
    write(&mut s, "Hm");
    s.heard();
    s.run("C-c s");
    assert!(
        s.heard()
            .pop()
            .unwrap()
            .starts_with("1 pending | viewed 1/103")
    );
    // The submit screen says the same in the mode line.
    s.run("C-c C-s");
    s.heard();
    s.run("C-c s");
    assert!(
        s.heard()
            .pop()
            .unwrap()
            .starts_with("1 pending | viewed 1/103")
    );
}

#[test]
fn the_submit_screen_closes_on_c_g_with_everything_pending_and_drops_and_goes_to_comments() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-submit-screen");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    goto(&mut s, "  + fn c() {}");
    s.run("c");
    write(&mut s, "One");
    goto(&mut s, "    fn d() {}");
    s.run("c");
    write(&mut s, "Two");
    // C-g closes the screen, sends nothing and drops nothing.
    s.run("C-c C-s");
    assert!(
        s.text()
            .starts_with("Forge:         GitHub github.com/acme/widgets\n"),
        "{}",
        s.text()
    );
    s.run("C-g");
    assert!(s.text().starts_with("#7"), "{}", s.text());
    assert!(writes(&bodies).is_empty());
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(kept["comments"].as_array().map(Vec::len), Some(2));
    // RET on a comment goes to it in the review.
    s.run("C-c C-s");
    goto(&mut s, "  lib.rs:3  One");
    s.run("RET");
    assert_eq!(probe_line(&mut s), "  ┃ Y you  on line 3 · pending");
    // k asks, and drops that comment and no other.
    s.run("C-c C-s");
    goto(&mut s, "  lib.rs:3  One");
    s.run("k");
    s.run("n o RET");
    assert!(
        std::fs::read_to_string(pending_file(&r))
            .unwrap()
            .contains("One")
    );
    s.run("k");
    s.run("y e s RET");
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(kept["comments"].as_array().map(Vec::len), Some(1));
    assert!(
        s.text()
            .contains("▾ Pending comments (1)\n  lib.rs:5  Two\n"),
        "{}",
        s.text()
    );
    // Nothing was sent, and q closes it as C-g does.
    s.run("q");
    assert!(s.text().starts_with("#7"), "{}", s.text());
    assert!(writes(&bodies).is_empty());
}

#[test]
fn o_offers_the_pull_request_page_and_a_failing_check_is_named_in_the_header() {
    let (url, _, _) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-browse");
    let mut s = server_for(&r, &url);
    let text = reviewing(&mut s);
    assert!(
        text.lines()
            .nth(1)
            .is_some_and(|line| squeezed(line).contains("✗ 1 lint ● 1 running · can't merge yet")),
        "{text}"
    );
    s.heard();
    s.run("o");
    assert!(s.heard().iter().all(|said| !said.contains("Error")));
}

// D2b: the header's reviewers, checks with logs, commit by commit, since your review, the
// batch of suggestions and the sign-in screen. The fake forges answer for them all.

const NAME: &str = "*vc-diff: #7*";

/// Waits until a buffer's text says something.
fn until_text(s: &mut Server, name: &str, needle: &str) -> String {
    until(s, |s| {
        buffer_text(s, name).is_some_and(|text| text.contains(needle))
    });
    buffer_text(s, name).unwrap()
}

/// Gives the keyboard to the window of a buffer if it has not got it.
fn focus(s: &mut Server, name: &str) {
    for _ in 0..5 {
        if s.text() == buffer_text(s, name).unwrap() {
            return;
        }
        s.run("C-x o");
    }
    panic!("no window shows {name}: {}", s.text());
}

/// No buffer holds the token, whatever was shown.
fn no_token_anywhere(s: &Server) {
    for (_, open) in s.editor.buffers() {
        assert!(
            !open.buffer().text().to_string().contains(TOKEN),
            "{} holds the token",
            open.name()
        );
    }
}

#[test]
fn the_details_name_reviewers_labels_and_whether_it_can_be_merged() {
    let (url, _) = serve(Mode::Normal);
    let r = repository("forge-d2b-header");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    let folded = buffer_text(&s, NAME).unwrap();
    assert_eq!(
        folded
            .lines()
            .nth(1)
            .map(squeezed)
            .map(|line| line.contains("✓ 1 ✗ 1 lint ● 1 running · can't merge yet")),
        Some(true),
        "{folded}"
    );
    let text = with_details(&mut s, NAME);
    for wanted in [
        "Reviewers B bob ✓ approved C carol ● requested",
        "Labels m9 package",
        "Checks ✓ 1 ✗ 1 lint ● 1 running",
        "Merge Cannot be merged yet: checks or reviews the branch requires are missing",
    ] {
        assert!(squeezed(&text).contains(wanted), "{wanted}\n{text}");
    }
}

#[test]
fn gitlab_and_forgejo_say_who_reviews_and_whether_it_merges_too() {
    let (url, _) = serve(Mode::Lab);
    let r = gitlab_repository("forge-d2b-lab-header");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    let text = with_details(&mut s, LAB_NAME);
    assert!(
        squeezed(&text).contains("Reviewers B bob ✓ approved C carol ● requested"),
        "{text}"
    );
    assert!(squeezed(&text).contains("Labels m9 "), "{text}");
    assert!(
        squeezed(&text).contains("Merge Cannot be merged yet: the pipeline must pass"),
        "{text}"
    );

    let (url, _) = serve(Mode::Forge);
    let r = forgejo_repository("forge-d2b-fg-header");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    review(&mut s, FG_NAME);
    let text = with_details(&mut s, FG_NAME);
    assert!(
        squeezed(&text).contains("Reviewers E erin ✓ approved C carol ● requested"),
        "{text}"
    );
    assert!(
        squeezed(&text).contains("Merge Cannot be merged yet: it has conflicts"),
        "{text}"
    );
}

#[test]
fn checks_are_listed_and_a_log_is_read_for_its_errors_and_shown_in_the_diff() {
    let (url, asked) = serve(Mode::Normal);
    let r = repository("forge-d2b-checks");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    // Room for the log's pane beside the list.
    s.run("C-x 1");
    s.run("K");
    let checks = "*vc-checks: #7*";
    let text = until_text(&mut s, checks, "Failing (1)");
    assert!(
        text.contains(
            "▾ Failing (1)\n  ✗ lint\n\n▾ Running (1)\n  … deploy\n\n▾ Passed (1)\n  ✓ build\n"
        ),
        "{text}"
    );
    focus(&mut s, checks);
    goto(&mut s, "  ✗ lint");
    s.run("RET");
    let pane = "*vc-checks-log*";
    let text = until_text(&mut s, pane, "lint · log, 5 lines · errors first");
    assert!(
        text.contains("error: this `if` has identical blocks\n  src/lib.rs:2:5  RET shows it in the diff\n\nerror: could not compile `widgets`\n\nwarning: unused import\n"),
        "{text}"
    );
    assert!(
        !text.contains('\u{1b}') && !text.contains("2026-12-01T"),
        "{text}"
    );
    // The log is asked for with the token, as the job's, and the token is never shown.
    let seen = asked.lock().unwrap().join("\n");
    assert!(
        seen.contains("GET /repos/acme/widgets/actions/jobs/102/logs [authorization: Bearer"),
        "{seen}"
    );
    no_token_anywhere(&s);
    // R asks, and yes has the forge run the failed jobs of the run again.
    focus(&mut s, checks);
    s.run("R");
    s.run("y e s RET");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !asked
        .lock()
        .unwrap()
        .iter()
        .any(|line| line.contains("POST /repos/acme/widgets/actions/runs/55/rerun-failed-jobs"))
    {
        assert!(std::time::Instant::now() < end, "nothing was re-run");
        s.take_reports();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // RET on the place moves the review to that line of the diff.
    focus(&mut s, pane);
    goto(&mut s, "  src/lib.rs:2:5  RET shows it in the diff");
    s.run("RET");
    let review_text = buffer_text(&s, NAME).unwrap();
    let wanted = review_text
        .lines()
        .position(|line| bare(line) == "  + fn b() { 1 }")
        .unwrap();
    s.eval(&format!(
        "(unless (equal? (hash-ref (hash-ref vc-reviews \"*vc-diff: #7*\") \"line\") {wanted}) (error! \"the review is not at the place\"))"
    ))
    .expect(&review_text);
    // A check that is no job has its own words and its annotations.
    s.run("K");
    focus(&mut s, checks);
    goto(&mut s, "  … deploy");
    s.run("RET");
    let text = until_text(&mut s, pane, "deploy · log,");
    assert!(
        text.contains("error: the preview failed\n  src/lib.rs:3  RET shows it in the diff\n"),
        "{text}"
    );
    assert!(text.contains("Preview is building"), "{text}");
}

#[test]
fn a_gitlab_job_is_read_from_its_trace_and_forgejo_says_it_has_no_log() {
    let (url, asked) = serve(Mode::Lab);
    let r = gitlab_repository("forge-d2b-lab-checks");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    s.run("C-x 1");
    s.run("K");
    let checks = "*vc-checks: !7*";
    until_text(&mut s, checks, "Failing (1)");
    focus(&mut s, checks);
    goto(&mut s, "  ✗ lint");
    s.run("RET");
    let text = until_text(&mut s, "*vc-checks-log*", "lint · log, 5 lines");
    assert!(
        text.contains("error: could not compile `widgets`"),
        "{text}"
    );
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("/jobs/12/trace"))
    );

    let (url, _) = serve(Mode::Forge);
    let r = forgejo_repository("forge-d2b-fg-checks");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    review(&mut s, FG_NAME);
    s.run("K");
    until_text(&mut s, "*vc-checks: #7*", "Failing (1)");
    focus(&mut s, "*vc-checks: #7*");
    goto(&mut s, "  ✗ lint");
    s.heard();
    s.run("RET");
    let said = s.heard().join(" | ");
    assert!(
        said.contains("Forgejo keeps no log of a check that is only a status"),
        "{said}"
    );
}

#[test]
fn commit_by_commit_and_since_your_review_show_other_changes_and_leave_comments_to_the_whole() {
    let (url, asked) = serve(Mode::Normal);
    let r = repository("forge-d2b-commits");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    s.run("m");
    let text = until_text(&mut s, NAME, " commit 1 of 3 ");
    assert!(text.contains(" commit 1 of 3 "), "{text}");
    assert!(
        text.contains("▾ README.md  ○ not viewed\n@@ -0,0 +1 @@\n   1  + first\n"),
        "{text}"
    );
    assert!(
        !text.contains("┃"),
        "no threads in a commit's changes: {text}"
    );
    s.run("n");
    let text = until_text(&mut s, NAME, " commit 2 of 3 ");
    assert!(text.contains("  + fn e() {}\n"), "{text}");
    // What goes on the whole pull request's lines is refused here.
    goto(&mut s, "  + fn e() {}");
    s.heard();
    s.run("c");
    let said = s.heard().join(" | ");
    assert!(
        said.contains("A comment goes on the lines of the whole pull request"),
        "{said}"
    );
    s.run("A");
    let text = until_text(&mut s, NAME, "  + fn b() { 1 }");
    assert!(!text.contains("Showing"), "{text}");
    // Since your review: the commit of it (c1aaaaaaaa) to the head, as the forge compares them.
    s.run("w");
    let text = until_text(
        &mut s,
        NAME,
        "Showing what changed since your last review (c1aaaaa → c3) · 2 commits",
    );
    assert!(
        text.contains("   5  + fn f() {}\n   6  + fn g() {}\n"),
        "{text}"
    );
    assert!(!text.contains("  + fn b() { 1 }"), "{text}");
    s.run("w");
    until_text(&mut s, NAME, "  + fn b() { 1 }");
    let seen = asked.lock().unwrap().join("\n");
    assert!(
        seen.contains("GET /repos/acme/widgets/compare/c1aaaaaaaa...c3 [authorization: Bearer"),
        "{seen}"
    );
    // Only reads were sent.
    assert!(
        seen.lines()
            .all(|line| line.starts_with("GET ") || line.starts_with("POST /graphql")),
        "{seen}"
    );
}

#[test]
fn after_a_force_push_since_your_review_is_refused_and_says_why() {
    let (url, _) = serve(Mode::Forced);
    let r = repository("forge-d2b-forced");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    s.heard();
    s.run("w");
    let said = heard_until(&mut s, "force-pushed");
    assert!(
        said.contains("Not shown: the pull request was force-pushed since your review"),
        "{said}"
    );
    assert!(!buffer_text(&s, NAME).unwrap().contains("Showing"));
}

#[test]
fn on_gitlab_and_forgejo_commits_are_stepped_to_from_the_details_and_since_asks_gitlab_straight() {
    let (url, asked) = serve(Mode::Lab);
    let r = gitlab_repository("forge-d2b-lab-commits");
    let mut s = server_for(&r, &url);
    lab_reviewing(&mut s);
    with_details(&mut s, LAB_NAME);
    goto(&mut s, "    c2bbbbb second  · B");
    s.run("RET");
    let text = until_text(&mut s, LAB_NAME, " commit 2 of 3 ");
    assert!(text.contains("  + fn e() {}\n"), "{text}");
    s.run("A");
    until_text(&mut s, LAB_NAME, "  + fn b() { 1 }");
    s.run("w");
    let text = until_text(
        &mut s,
        LAB_NAME,
        "Showing what changed since your last review (c2bbbbb → c3)",
    );
    assert!(text.contains("  + fn f() {}\n"), "{text}");
    let seen = asked.lock().unwrap().join("\n");
    assert!(
        seen.contains("/repository/compare?from=c2bbbbbbbb&to=c3&straight=true"),
        "{seen}"
    );

    let (url, _) = serve(Mode::Forge);
    let r = forgejo_repository("forge-d2b-fg-commits");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("R");
    review(&mut s, FG_NAME);
    with_details(&mut s, FG_NAME);
    goto(&mut s, "    c2bbbbb second  · B");
    s.run("RET");
    let text = until_text(&mut s, FG_NAME, " commit 2 of 3 ");
    assert!(text.contains("  + fn e() {}\n"), "{text}");
    s.run("A");
    until_text(&mut s, FG_NAME, "  + fn b() { 1 }");
    s.heard();
    s.run("w");
    let said = heard_until(&mut s, "cannot compare");
    assert!(
        said.contains("Not shown: this forge's API cannot compare two commits"),
        "{said}"
    );
}

#[test]
fn a_batch_of_suggestions_is_applied_together_with_the_same_checks() {
    let (r, mut s, bodies) = suggest_repository("forge-d2b-batch");
    reviewing(&mut s);
    let one = "  ┃ ⇢ suggestion · line 2 · a applies it · B adds it to the batch";
    let two = "  ┃ ⇢ suggestion · lines 4–5 · a applies it · B adds it to the batch";
    goto(&mut s, one);
    s.run("B");
    let text = until_text(
        &mut s,
        NAME,
        "line 2 · a applies it · in the batch (B takes it out)",
    );
    assert!(text.contains(two), "{text}");
    // Nothing is applied by adding to the batch.
    assert_eq!(lib_of(&r), LIB);
    goto(&mut s, two);
    s.run("B");
    s.run("B");
    goto(&mut s, two);
    s.run("B");
    let text = buffer_text(&s, NAME).unwrap();
    assert!(
        text.contains("lines 4–5 · a applies it · in the batch (B takes it out)"),
        "{text}"
    );
    assert!(
        text.contains("suggestion, line 2 · in batch") || text.contains("· in the batch"),
        "{text}"
    );
    s.run("C-c C-a");
    open_asked(&mut s);
    assert_eq!(
        lib_of(&r),
        "fn a() {}\nfn b() { 2 }\nfn c() {}\n// green\nfn d() { }\n"
    );
    let message = s.text();
    assert!(
        message.contains("- bob: src/lib.rs, line 2\n- carol: src/lib.rs, lines 4-5\n"),
        "{message}"
    );
    assert!(writes(&bodies).is_empty());
    // The batch is empty once it is applied.
    s.run("C-c C-k");
    let text = buffer_text(&s, NAME).unwrap();
    assert!(!text.contains("in the batch"), "{text}");
}

#[test]
fn the_sign_in_screen_says_what_holds_a_token_without_one_and_r_reads_again() {
    let (url, _) = serve(Mode::Normal);
    let r = repository("forge-d2b-signin");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    s.command(
        "probe-signin",
        "C-c s",
        "(vc-review-signin! cx (buffer-name cx) \"not signed in to github.com: run gh auth login\")",
    );
    s.run("C-c s");
    // The screen takes the review's own buffer, as the design has it.
    let text = until_text(&mut s, NAME, "Sign in to a forge");
    for wanted in [
        "Sign in to a forge  origin: github.com/",
        "GitHub",
        "Sign in to github.com with",
        "runs gh auth login --hostname github.com in a terminal",
        "GH_TOKEN",
        "VYNE_FORGE_TOKEN_GITHUB_COM",
        "vyne-forge / github.com",
        "Nothing is sent until you submit one.",
        "A token typed with t is hidden as it is typed",
    ] {
        assert!(text.contains(wanted), "{wanted}\n{text}");
    }
    no_token_anywhere(&s);
    // A typed token is tried on the forge and kept (here in memory: no test touches the
    // keychain); it is in no buffer.
    s.run("t");
    s.enter(A, TOKEN);
    s.run("RET");
    heard_until(&mut s, "Kept in your keychain for me");
    no_token_anywhere(&s);
    s.run("r");
    until_text(&mut s, NAME, "▸ details");
    // A read that fails draws the second card, from which l goes back to signing in.
    s.command(
        "probe-failed",
        "C-c f",
        "(vc-review-failed! cx (buffer-name cx) \"github.com timed out\")",
    );
    s.run("C-c f");
    let text = buffer_text(&s, NAME).unwrap();
    assert!(
        text.contains("Cannot read the pull request from github.com")
            && text.contains("github.com timed out")
            && text.contains("l  Sign in again"),
        "{text}"
    );
    s.run("l");
    until_text(&mut s, NAME, "Sign in to a forge");
}

fn rows_of(s: &Server, surface: &str, model: &str) -> Vec<String> {
    s.editor
        .surfaces()
        .by_name(surface)
        .map(|found| {
            found
                .shown("table", model)
                .iter()
                .map(|one| one.row.text.clone())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn lists_are_read_into_a_store_that_opens_offline_and_a_comment_is_sent_only_when_asked() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-topics");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("N");
    let list = "*forge: acme/widgets*";
    until(&mut s, |s| rows_of(s, list, "topics") == ["#7"]);
    s.run("t");
    assert_eq!(rows_of(&s, list, "topics"), ["#88"]);
    let store = r.0.join(".git/vyne/forge/acme-widgets.json");
    let kept = std::fs::read_to_string(&store).unwrap();
    assert!(
        kept.contains("Status is slow") && !kept.contains(TOKEN),
        "{kept}"
    );

    // The issue, from the store and then as the forge has it.
    s.run("RET");
    s.settle();
    until(&mut s, |s| {
        buffer_text(s, "*forge: #88*").is_some_and(|text| text.contains("runs on a task"))
    });
    let text = buffer_text(&s, "*forge: #88*").unwrap();
    assert!(text.starts_with("#88  Status is slow  open"), "{text}");
    assert!(text.contains("  # Seen"), "{text}");

    let posts = |bodies: &Mutex<Vec<Sent>>| {
        let all = bodies.lock().unwrap();
        all.iter()
            .filter(|(method, path, _)| method == "POST" && path.ends_with("/comments"))
            .map(|(_, _, body)| body.clone())
            .collect::<Vec<_>>()
    };
    assert!(posts(&bodies).is_empty());
    // A comment kept with C-c C-k is a draft on disk, and comes back; C-c C-c sends it.
    s.run("c");
    open_asked(&mut s);
    s.enter(A, "Tried it.");
    s.run("C-c C-k");
    let drafts = r.0.join(".git/vyne/forge/drafts.json");
    assert!(
        std::fs::read_to_string(&drafts)
            .unwrap()
            .contains("Tried it.")
    );
    assert!(posts(&bodies).is_empty());
    s.run("c");
    open_asked(&mut s);
    assert!(s.text().contains("\nTried it."), "{}", s.text());
    s.run("C-c C-c");
    until(&mut s, |_| !posts(&bodies).is_empty());
    assert!(
        posts(&bodies)[0].contains("Tried it."),
        "{:?}",
        posts(&bodies)
    );
    until(&mut s, |_| {
        !std::fs::read_to_string(&drafts)
            .unwrap()
            .contains("Tried it.")
    });
}

#[test]
fn notifications_are_marked_done_and_a_merge_is_edited_asked_and_sent_with_the_head_seen() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-merge");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("N");
    let list = "*forge: acme/widgets*";
    until(&mut s, |s| rows_of(s, list, "topics") == ["#7"]);

    // The notifications: what needs you is above the updates, and d takes one away.
    s.run("N");
    let notes = "*forge: notifications*";
    until(&mut s, |s| rows_of(s, notes, "notes").len() == 4);
    let rows = rows_of(&s, notes, "notes");
    assert!(rows[1].contains("review requested"), "{rows:?}");
    s.run("d");
    until(&mut s, |s| rows_of(s, notes, "notes").len() == 2);
    assert!(
        bodies
            .lock()
            .unwrap()
            .iter()
            .any(|(method, path, _)| method == "DELETE" && path == "/notifications/threads/5")
    );
    s.run("q");

    // The merge: nothing is sent until the message was edited and the question answered.
    let puts = |bodies: &Mutex<Vec<Sent>>| {
        bodies
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, path, _)| method == "PUT" && path.ends_with("/merge"))
            .map(|(_, _, body)| body.clone())
            .collect::<Vec<_>>()
    };
    s.run("M");
    s.run("m");
    until(&mut s, |s| {
        buffer_text(s, "FORGE_EDITMSG").is_some_and(|text| text.contains("Fix the bug (#7)"))
    });
    assert!(
        buffer_text(&s, "FORGE_EDITMSG")
            .unwrap()
            .contains("Fix the bug (#7)")
    );
    s.run("C-c C-c");
    assert!(puts(&bodies).is_empty());
    s.run("y e s RET");
    until(&mut s, |_| !puts(&bodies).is_empty());
    let sent: Value = serde_json::from_str(&puts(&bodies)[0]).unwrap();
    assert_eq!(sent["sha"], "c3");
    assert_eq!(sent["merge_method"], "merge");
    assert_eq!(sent["commit_title"], "Fix the bug (#7)");
}

#[test]
fn a_pull_request_is_begun_from_the_branch_and_an_issue_is_closed_only_after_asking() {
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-create");
    let mut s = server_for(&r, &url);
    s.run("C-x g");
    s.heard();
    s.run("N");
    let list = "*forge: acme/widgets*";
    until(&mut s, |s| rows_of(s, list, "topics") == ["#7"]);
    let sent = |bodies: &Mutex<Vec<Sent>>, method: &str, path: &str| {
        bodies
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, p, _)| m == method && p == path)
            .map(|(_, _, body)| body.clone())
            .collect::<Vec<_>>()
    };
    s.run("c");
    open_asked(&mut s);
    let text = buffer_text(&s, "FORGE_EDITMSG").unwrap();
    assert!(text.contains("not pushed as it is: push first"), "{text}");
    assert!(text.contains("Base: main\nDraft: no"), "{text}");
    s.run("C-c C-c");
    s.settle();
    let heard = s.heard();
    assert!(
        heard.iter().any(|line| line.contains("push it first")),
        "{heard:?}"
    );
    git(&r, &["update-ref", "refs/remotes/origin/feature", "HEAD"]);
    s.run("C-c C-c");
    assert!(sent(&bodies, "POST", "/repos/acme/widgets/pulls").is_empty());
    s.run("y e s RET");
    until(&mut s, |_| {
        !sent(&bodies, "POST", "/repos/acme/widgets/pulls").is_empty()
    });
    let made: Value =
        serde_json::from_str(&sent(&bodies, "POST", "/repos/acme/widgets/pulls")[0]).unwrap();
    assert_eq!(
        (
            made["head"].as_str(),
            made["base"].as_str(),
            made["title"].as_str()
        ),
        (Some("feature"), Some("main"), Some("feature"))
    );
    assert_eq!(made["draft"], false);

    // An issue is closed from its own screen, and not before the question is answered.
    s.run("t");
    s.run("RET");
    until(&mut s, |s| {
        buffer_text(s, "*forge: #88*").is_some_and(|text| text.contains("runs on a task"))
    });
    s.run("x");
    assert!(sent(&bodies, "PATCH", "/repos/acme/widgets/issues/88").is_empty());
    s.run("y e s RET");
    until(&mut s, |_| {
        !sent(&bodies, "PATCH", "/repos/acme/widgets/issues/88").is_empty()
    });
    assert_eq!(
        sent(&bodies, "PATCH", "/repos/acme/widgets/issues/88")[0],
        r#"{"state":"closed"}"#
    );
}

#[test]
fn an_agent_drafts_comments_on_the_lines_of_the_diff_into_the_pending_review_and_sends_nothing() {
    let Some(program) = std::fs::canonicalize(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/debug/fake-acp-agent"),
    )
    .ok() else {
        eprintln!("fake-acp-agent is not built: cargo build -p vyne-acp --bin fake-acp-agent");
        return;
    };
    let (url, _, bodies) = serve_with_bodies(Mode::Normal);
    let r = repository("forge-agent");
    let mut s = server_for(&r, &url);
    reviewing(&mut s);
    s.eval(&format!(
        "(acp-define-agent! \"fake\" \"{}\" (list \"1\") #t) (set! vc-review-agent-name \"fake\")",
        program.display()
    ))
    .unwrap();
    s.run("i");
    s.run("n o RET");
    assert!(!pending_file(&r).exists());
    s.run("i");
    s.run("y e s RET");
    heard_until(&mut s, "drafted 1 comment, 1 left out");
    // The comment is in the pending file, marked as the agent's; the other was not on a line.
    let kept: Value = serde_json::from_slice(&std::fs::read(pending_file(&r)).unwrap()).unwrap();
    assert_eq!(kept["comments"].as_array().unwrap().len(), 1, "{kept}");
    let comment = &kept["comments"][0];
    assert_eq!(
        (
            comment["path"].as_str(),
            comment["line"].as_u64(),
            comment["side"].as_str()
        ),
        (Some("src/lib.rs"), Some(2), Some("RIGHT"))
    );
    assert!(comment["by"].as_str().unwrap().contains("fake"), "{kept}");
    // It shows as the agent's, and nothing was sent to the forge.
    let text = until_text(&mut s, "*vc-diff: #7*", "drafted, on");
    assert!(text.contains("is that meant"), "{text}");
    assert!(writes(&bodies).is_empty(), "{:?}", writes(&bodies));
}
