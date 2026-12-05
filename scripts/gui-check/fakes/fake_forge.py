#!/usr/bin/env python3
"""A GitHub for the GUI check: pull request 7 of acme/widgets with files, review threads, checks and
commits, as canned JSON on a port of this machine. Prints the port, then serves until killed."""
import json
import datetime
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PATCH = "@@ -1,3 +1,5 @@\n fn a() {}\n-fn b() {}\n+fn b() { 1 }\n+fn c() {}\n+// todo\n fn d() {}"
CI_LOG = ("2026-12-01T10:00:00.1234567Z Compiling widgets\n2026-12-01T10:00:01.0000000Z error: this `if` has identical blocks\n"
          "2026-12-01T10:00:01.0000000Z   --> src/lib.rs:2:5\n2026-12-01T10:00:03.0000000Z error: could not compile `widgets`\n")


def ago(days):
    """A time that many days back from now, so that "3 days ago" reads the same on every run."""
    t = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=days)
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def comment(ident, text, author, at):
    return {"databaseId": ident, "body": text, "createdAt": at, "author": {"login": author}}


THREADS = {"data": {"repository": {"pullRequest": {"reviewThreads": {
    "pageInfo": {"hasNextPage": False, "endCursor": None},
    "nodes": [
        {"id": "T1", "isResolved": False, "isOutdated": False, "path": "src/lib.rs", "line": 2, "startLine": None,
         "diffSide": "RIGHT", "comments": {"nodes": [
             comment(101, "Please note this\nsecond line", "bob", ago(3.5)),
             comment(102, "ok", "carol", ago(2.5))]}},
        {"id": "T2", "isResolved": True, "isOutdated": False, "path": "src/lib.rs", "line": 2, "startLine": None,
         "diffSide": "LEFT", "comments": {"nodes": [comment(103, "done", "dave", ago(3.5))]}},
        {"id": "T3", "isResolved": False, "isOutdated": True, "path": "src/lib.rs", "line": None, "startLine": None,
         "diffSide": "RIGHT", "comments": {"nodes": [comment(104, "old remark", "erin", "2026-11-01T10:00:00Z")]}}]}}}}}

def thread(ident, resolved, outdated, line, start, side, author, text):
    return {"id": ident, "isResolved": resolved, "isOutdated": outdated, "path": "src/lib.rs", "line": line,
            "startLine": start, "diffSide": side, "comments": {"nodes": [
                comment(int(ident[1:]), text, author, ago(3.5))]}}


if "suggest" in sys.argv[1:]:
    THREADS = {"data": {"repository": {"pullRequest": {"reviewThreads": {
        "pageInfo": {"hasNextPage": False, "endCursor": None}, "nodes": [
            thread("T1", False, False, 2, None, "RIGHT", "bob", "Use two:\n```suggestion\nfn b() { 2 }\n```"),
            thread("T4", False, False, 5, 4, "RIGHT", "carol", "~~~suggestion\n// green\nfn d() { }\n~~~"),
            thread("T5", True, False, 3, None, "RIGHT", "dave", "```suggestion\nfn c() { 3 }\n```")]}}}}}

FILES = [
    {"filename": "src/lib.rs", "status": "modified", "additions": 3, "deletions": 1, "patch": PATCH},
    {"filename": "img.png", "status": "added", "additions": 0, "deletions": 0},
    {"filename": "new.rs", "previous_filename": "old.rs", "status": "renamed", "additions": 0, "deletions": 0,
     "patch": "@@ -1 +1 @@\n-a\n+b"},
]

PR = {"title": "Fix the bug", "body": "Line one\nline two", "user": {"login": "alice"}, "state": "open",
      "merged": False, "draft": False, "html_url": "https://github.com/acme/widgets/pull/7", "node_id": "PR_node",
      "base": {"ref": "main", "sha": "b1"}, "head": {"ref": "feature", "sha": "c3"},
      "labels": [{"name": "m9"}, {"name": "package"}], "requested_reviewers": [{"login": "carol"}],
      "mergeable": True, "mergeable_state": "blocked"}

ROUTES = {
    "/user": {"login": "me"},
    "/repos/acme/widgets/pulls": [{"number": 7}],
    "/repos/acme/widgets/pulls/7": PR,
    "/repos/acme/widgets/commits/c3/check-runs": {"check_runs": [
        {"id": 101, "name": "build", "status": "completed", "conclusion": "success", "started_at": "2026-12-01T10:00:00Z", "completed_at": "2026-12-01T10:04:11Z"},
        {"id": 102, "name": "lint", "status": "completed", "conclusion": "failure", "started_at": "2026-12-01T10:00:00Z", "completed_at": "2026-12-01T10:01:40Z"},
        {"id": 103, "name": "deploy", "status": "in_progress", "conclusion": None}]},
    "/repos/acme/widgets/pulls/7/commits": [
        {"sha": "c1aaaaaaaa", "commit": {"message": "first commit\n\nbody", "author": {"name": "A"}}, "author": {"login": "alice"}},
        {"sha": "c2bbbbbbbb", "commit": {"message": "second", "author": {"name": "B"}}, "author": None},
        {"sha": "c3cccccccc", "commit": {"message": "third", "author": {"name": "A"}}, "author": {"login": "alice"}}],
    "/repos/acme/widgets/pulls/7/reviews": [
        {"user": {"login": "me"}, "state": "COMMENTED", "commit_id": "c1aaaaaaaa"},
        {"user": {"login": "bob"}, "state": "APPROVED", "commit_id": "c3cccccccc"}],
    "/repos/acme/widgets/pulls/7/files": FILES,
    "/repos/acme/widgets/compare/c1aaaaaaaa...c3": {"merge_base_commit": {"sha": "c1aaaaaaaa"}, "files": [
        {"filename": "src/lib.rs", "status": "modified", "additions": 2, "deletions": 0,
         "patch": "@@ -4,2 +4,4 @@\n fn d() {}\n+fn f() {}\n+fn g() {}\n x"}]},
    "/repos/acme/widgets/commits/c1aaaaaaaa": {"files": [
        {"filename": "README.md", "status": "added", "additions": 1, "deletions": 0, "patch": "@@ -0,0 +1 @@\n+first"}]},
    "/repos/acme/widgets/commits/c2bbbbbbbb": {"files": [
        {"filename": "src/lib.rs", "status": "modified", "additions": 1, "deletions": 0,
         "patch": "@@ -3,2 +3,3 @@\n fn c() {}\n+fn e() {}\n fn d() {}"}]},
    "/repos/acme/widgets/commits/c3cccccccc": {"files": [
        {"filename": "src/lib.rs", "status": "modified", "additions": 2, "deletions": 0,
         "patch": "@@ -4,2 +4,4 @@\n fn d() {}\n+fn f() {}\n+fn g() {}\n x"}]},
}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        import os
        if os.environ.get("FAKE_FORGE_LOG"):
            with open(os.environ["FAKE_FORGE_LOG"], "a") as log:
                log.write(self.requestline + "\n")

    def reply(self, body, code=200, raw=False):
        data = (body if raw else json.dumps(body)).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        path = self.path.split("?")[0]
        query = dict(q.split("=", 1) for q in self.path.partition("?")[2].split("&") if "=" in q)
        page = int(query.get("page", 1))
        if path == "/repos/acme/widgets/actions/jobs/102/logs":
            return self.reply(CI_LOG, raw=True)
        if path in ROUTES:
            return self.reply(ROUTES[path] if page == 1 else [])
        self.reply({}, 404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        if self.path == "/graphql":
            if "viewerViewedState" in body:
                return self.reply({"data": {"repository": {"pullRequest": {"files": {
                    "pageInfo": {"hasNextPage": False, "endCursor": None},
                    "nodes": [{"path": "src/lib.rs", "viewerViewedState": "VIEWED"},
                              {"path": "img.png", "viewerViewedState": "UNVIEWED"}]}}}}})
            if "mutation" in body:
                return self.reply({"data": {"ok": {}}})
            return self.reply(THREADS)
        self.reply({"id": 1})


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
print(server.server_address[1], flush=True)
server.serve_forever()
