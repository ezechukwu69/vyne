#!/usr/bin/env python3
"""A language server that says the same things about any file, for the GUI check: diagnostics when a
file opens, code lenses on `fn main`, a hover, inlay hints and completions. Standard library only."""
import json
import re
import sys


def read():
    length = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        if line.lower().startswith(b"content-length:"):
            length = int(line.split(b":")[1])
    return json.loads(sys.stdin.buffer.read(length))


def send(message):
    body = json.dumps(message).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def pos(line, a, b):
    return {"start": {"line": line, "character": a}, "end": {"line": line, "character": b}}


texts = {}


def lines_of(uri):
    return texts.get(uri, "").split("\n")


def diagnostics(uri):
    out = []
    for n, line in enumerate(lines_of(uri)):
        m = re.search(r"Editor::new\(\)", line)
        if m:
            out.append({"range": pos(n, m.start(), m.end()), "severity": 1, "source": "rust-analyzer", "code": "E0308",
                        "message": "mismatched types\nexpected `u32`, found `usize`"})
        m = re.search(r"\bseen\b", line)
        if m and "let mut" in line:
            out.append({"range": pos(n, m.start(), m.end()), "severity": 2, "source": "clippy",
                        "message": "unused variable: `seen`"})
        m = re.search(r"\.to_string\(\)", line)
        if m:
            out.append({"range": pos(n, m.start(), m.end()), "severity": 2, "source": "clippy",
                        "message": "redundant clone"})
        m = re.search(r"println!", line)
        if m:
            out.append({"range": pos(n, m.start(), m.end()), "severity": 3, "source": "eslint",
                        "message": "prefer const"})
    return out


while True:
    msg = read()
    if msg is None:
        break
    method, ident = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"id": ident, "result": {"capabilities": {
            "textDocumentSync": 1, "hoverProvider": True, "codeLensProvider": {},
            "inlayHintProvider": True, "completionProvider": {"triggerCharacters": ["."]},
            "referencesProvider": True, "documentHighlightProvider": True,
            "renameProvider": {"prepareProvider": True},
            "executeCommandProvider": {"commands": ["fake.run"]}}}})
    elif method == "textDocument/didOpen":
        doc = msg["params"]["textDocument"]
        texts[doc["uri"]] = doc["text"]
        send({"method": "textDocument/publishDiagnostics",
              "params": {"uri": doc["uri"], "diagnostics": diagnostics(doc["uri"])}})
    elif method == "textDocument/didChange":
        doc = msg["params"]["textDocument"]
        texts[doc["uri"]] = msg["params"]["contentChanges"][-1]["text"]
        send({"method": "textDocument/publishDiagnostics",
              "params": {"uri": doc["uri"], "diagnostics": diagnostics(doc["uri"])}})
    elif method == "textDocument/hover":
        send({"id": ident, "result": {"contents": {"kind": "markdown",
              "value": "```rust\nfn main()\n```\nWhere it starts. The editor opens `PLAN.md` and runs."}}})
    elif method == "textDocument/codeLens":
        out = []
        for n, line in enumerate(lines_of(msg["params"]["textDocument"]["uri"])):
            if line.startswith("fn main"):
                r = pos(n, 0, 0)
                out.append({"range": r, "command": {"title": "Run", "command": "rust-analyzer.runSingle",
                            "arguments": [{"kind": "cargo", "label": "main", "args": {
                                "cwd": "/tmp", "overrideCargo": "echo", "cargoArgs": ["run"], "executableArgs": []}}]}})
                out.append({"range": r, "command": {"title": "Debug", "command": "rust-analyzer.debugSingle",
                            "arguments": [{"kind": "cargo", "label": "main", "args": {
                                "cwd": "/tmp", "overrideCargo": "echo", "cargoArgs": ["run"], "executableArgs": []}}]}})
            if line.startswith("fn run"):
                out.append({"range": pos(n, 0, 0), "command": {"title": "1 reference", "command": "fake.run"}})
        send({"id": ident, "result": out})
    elif method == "textDocument/inlayHint":
        out = []
        for n, line in enumerate(lines_of(msg["params"]["textDocument"]["uri"])):
            m = re.search(r"let (mut )?(\w+)", line)
            if m:
                out.append({"position": {"line": n, "character": m.end()}, "label": ": Editor", "kind": 1})
        send({"id": ident, "result": out})
    elif method == "textDocument/completion":
        send({"id": ident, "result": {"isIncomplete": False, "items": [
            {"label": "editor", "kind": 6, "detail": "Editor"},
            {"label": "edit_distance", "kind": 3, "detail": "fn(&str, &str) -> usize"},
            {"label": "editable", "kind": 5, "detail": "bool"}]}})
    elif method in ("textDocument/references", "textDocument/documentHighlight", "textDocument/prepareRename"):
        uri = msg["params"]["textDocument"]["uri"]
        at = msg["params"]["position"]
        text = lines_of(uri)[at["line"]] if at["line"] < len(lines_of(uri)) else ""
        found = [m for m in re.finditer(r"\w+", text) if m.start() <= at["character"] <= m.end()]
        if not found:
            send({"id": ident, "result": None})
        elif method == "textDocument/prepareRename":
            send({"id": ident, "result": pos(at["line"], found[0].start(), found[0].end())})
        else:
            word = found[0].group()
            places = [pos(n, m.start(), m.end()) for n, line in enumerate(lines_of(uri))
                      for m in re.finditer(r"\b" + re.escape(word) + r"\b", line)]
            send({"id": ident, "result": [{"uri": uri, "range": r} if method == "textDocument/references"
                                          else {"range": r} for r in places]})
    elif method == "shutdown":
        send({"id": ident, "result": None})
    elif method == "exit":
        break
    elif ident is not None and method:
        send({"id": ident, "result": None})
