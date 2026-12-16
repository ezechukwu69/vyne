#!/usr/bin/env python3
"""A debug adapter for the GUI check: it stops at the first breakpoint it is given and answers with a
stack, locals and a watch. Speaks the Debug Adapter Protocol on standard input and output."""
import json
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


seq = 0


def send(message):
    global seq
    seq += 1
    message["seq"] = seq
    body = json.dumps(message).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def event(name, body=None):
    send({"type": "event", "event": name, "body": body or {}})


breakpoints, path = [], None
while True:
    msg = read()
    if msg is None:
        break
    command = msg.get("command")

    def ok(body=None):
        send({"type": "response", "request_seq": msg["seq"], "success": True, "command": command, "body": body or {}})

    if command == "initialize":
        ok({"supportsConfigurationDoneRequest": True})
    elif command in ("launch", "attach"):
        event("output", {"category": "console", "output": "Launched app (flutter, debug)\n"})
        event("initialized")
        ok()
    elif command == "setBreakpoints":
        path = msg["arguments"]["source"]["path"]
        lines = [b["line"] for b in msg["arguments"].get("breakpoints", [])]
        breakpoints = lines or breakpoints
        ok({"breakpoints": [{"verified": True, "line": n} for n in lines]})
    elif command == "configurationDone":
        ok()
        event("output", {"category": "stdout", "output": "Hot reload on save: 1 of 1 libraries reloaded in 212 ms\n"})
        if breakpoints:
            event("stopped", {"reason": "breakpoint", "threadId": 1})
    elif command == "threads":
        ok({"threads": [{"id": 1, "name": "main isolate"}]})
    elif command == "stackTrace":
        ok({"stackFrames": [
            {"id": 7, "name": "Counter.increment", "line": breakpoints[0] if breakpoints else 1, "column": 1,
             "source": {"path": path, "name": "main.rs"}},
            {"id": 8, "name": "_HomeState.onTap", "line": 1, "column": 1, "source": {"path": path, "name": "main.rs"}},
            {"id": 9, "name": "GestureRecognizer.invoke", "line": 1, "column": 1, "source": {"path": path}}]})
    elif command == "scopes":
        ok({"scopes": [{"name": "Locals", "variablesReference": 9}]})
    elif command == "variables":
        if msg["arguments"]["variablesReference"] == 9:
            ok({"variables": [{"name": "editor", "value": "Editor", "variablesReference": 10},
                              {"name": "seen", "value": "41", "variablesReference": 0},
                              {"name": "by", "value": "1", "variablesReference": 0}]})
        else:
            ok({"variables": [{"name": "lines", "value": "[]", "variablesReference": 0}]})
    elif command == "evaluate":
        said = msg["arguments"].get("expression", "")
        if said.startswith("print "):
            for n in range(int(said.split()[1])):
                event("output", {"category": "stdout", "output": f"printed line {n + 1}\n"})
        ok({"result": "false", "variablesReference": 0})
    elif command == "disconnect":
        ok()
        event("terminated")
        break
    else:
        ok()
