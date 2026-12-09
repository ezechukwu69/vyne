//! An agent that speaks ACP v1, v2 or both, for the tests (and `fake-acp-agent`, which runs
//! it over standard input and output). What it does in a turn depends on the prompt's text:
//!
//! - `plan`: sends a plan and a message.
//! - `steps PATH`: (v1) a plan, a message, a finished read and a queued command of tool steps, then asks
//!   permission to edit `PATH` (its first line uppercased).
//! - `ask`: asks permission to run `cargo test`, then says what was chosen.
//! - `write PATH`: (v1) writes `PATH`, then says what came back.
//! - `run`: (v1) starts `echo hi` in a terminal and says its output.
//! - `wrote PATH`: (v2) changes `PATH` on disk itself and reports the diff.
//! - `edit`: asks permission for an edit that changes two places of a file.
//! - `json`: answers with a JSON value.
//! - `Review ...` (a pull request's review): answers with two comments, one on a line the
//!   test's diff shows and one on no line.
//! - a prompt holding `orchestrator task: plan|assign|group` (the board's orchestrator): answers
//!   with a valid plan, an assignment of the card named after `card_id: ` (90% sure, 30% if the
//!   prompt says UNSURE) or an empty grouping, in a fenced block.
//! - `loop`: works until it is cancelled.
//! - anything else: says `hello`.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

/// What the fake agent speaks and does wrong.
#[derive(Clone, Debug)]
pub struct Fake {
    /// The versions it speaks.
    pub speaks: Vec<u32>,
    /// Answers `initialize` with this version whatever was asked.
    pub rogue: Option<u32>,
    pub name: String,
}

impl Fake {
    pub fn speaking(speaks: &[u32]) -> Self {
        Self {
            speaks: speaks.to_vec(),
            rogue: None,
            name: "fake".to_owned(),
        }
    }
}

struct Peer<R, W> {
    input: R,
    output: W,
    next: u64,
}

impl<R: BufRead, W: Write> Peer<R, W> {
    fn read(&mut self) -> Option<Value> {
        let mut line = String::new();
        loop {
            line.clear();
            if self.input.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if let Ok(value) = serde_json::from_str(line.trim()) {
                return Some(value);
            }
        }
    }

    fn send(&mut self, value: &Value) {
        let _ = writeln!(self.output, "{value}");
        let _ = self.output.flush();
    }

    fn result(&mut self, id: &Value, result: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn error(&mut self, id: &Value, code: i64, message: &str, data: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message, "data": data}}));
    }

    fn update(&mut self, session: &str, update: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}));
    }

    /// Asks the client something and waits for the answer (cancelled if told to stop).
    fn ask(&mut self, method: &str, params: Value) -> Option<Result<Value, Value>> {
        self.next += 1;
        let id = json!(format!("f{}", self.next));
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.read()?;
            if message["id"] == id && message.get("method").is_none() {
                return Some(match message.get("error") {
                    Some(error) => Err(error.clone()),
                    None => Ok(message["result"].clone()),
                });
            }
            if message["method"] == "session/cancel" {
                return None;
            }
        }
    }
}

/// Serves one connection until the client goes away.
pub fn serve(input: impl BufRead, output: impl Write, fake: &Fake) {
    let mut peer = Peer {
        input,
        output,
        next: 0,
    };
    let mut version = 1;
    let mut session = String::from("fake-session");
    while let Some(message) = peer.read() {
        let (Some(method), id) = (message["method"].as_str(), message.get("id").cloned()) else {
            continue;
        };
        let params = &message["params"];
        let Some(id) = id else { continue };
        match method {
            "initialize" => {
                let asked = params["protocolVersion"].as_u64().unwrap_or(1) as u32;
                let best = fake.speaks.iter().copied().filter(|v| *v <= asked).max();
                let answer = match (fake.rogue, best) {
                    (Some(rogue), _) => rogue,
                    (None, Some(best)) => best,
                    // A v1-only agent answers its own latest, as v1 says.
                    (None, None) if fake.speaks.contains(&1) => 1,
                    (None, None) => {
                        peer.error(
                            &id,
                            -32022,
                            "Unsupported protocol version",
                            json!({"requested": asked, "supported": fake.speaks}),
                        );
                        continue;
                    }
                };
                version = answer;
                let info = json!({"name": fake.name, "version": "0.0.1"});
                let mut result = json!({"protocolVersion": answer, "authMethods": []});
                if answer >= 2 {
                    result["info"] = info;
                } else {
                    result["agentInfo"] = info;
                    result["agentCapabilities"] = json!({"loadSession": true});
                }
                peer.result(&id, result);
            }
            "session/new" => {
                session = "sess-1".to_owned();
                let mut result = json!({"sessionId": session});
                if version == 1 {
                    result["modes"] = json!({"currentModeId": "ask", "availableModes": [
                        {"id": "ask", "name": "Ask"}, {"id": "code", "name": "Code"}]});
                } else {
                    result["configOptions"] = json!([{
                        "configId": "model", "name": "Model", "type": "select", "category": "model",
                        "currentValue": "small", "options": [{"value": "small", "name": "Small"}, {"value": "big", "name": "Big"}]}]);
                }
                peer.result(&id, result);
            }
            "session/load" | "session/resume" => {
                // History comes before the answer, as the protocol says.
                peer.update(
                    &session,
                    chunk(version, "m0", "agent_message_chunk", "replayed"),
                );
                peer.result(&id, json!({}));
            }
            "session/set_mode" | "session/set_config_option" => peer.result(&id, json!({})),
            "authenticate" | "auth/login" | "auth/logout" => peer.result(&id, json!({})),
            "session/prompt" => {
                let text = params["prompt"]
                    .as_array()
                    .and_then(|p| p.last())
                    .and_then(|b| b["text"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                turn(&mut peer, &id, version, &session, &text);
            }
            other => peer.error(&id, -32601, &format!("{other} is unknown"), Value::Null),
        }
    }
}

fn chunk(version: u32, id: &str, kind: &str, text: &str) -> Value {
    let mut update = json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}});
    if version >= 2 {
        update["messageId"] = json!(id);
    }
    update
}

fn state(
    peer: &mut Peer<impl BufRead, impl Write>,
    session: &str,
    state: &str,
    stop: Option<&str>,
) {
    let mut update = json!({"sessionUpdate": "state_update", "state": state});
    if let Some(stop) = stop {
        update["stopReason"] = json!(stop);
    }
    peer.update(session, update);
}

fn turn(
    peer: &mut Peer<impl BufRead, impl Write>,
    id: &Value,
    version: u32,
    session: &str,
    text: &str,
) {
    if version >= 2 {
        peer.result(id, json!({"messageId": "turn-1"}));
        state(peer, session, "running", None);
    }
    let say = |peer: &mut Peer<_, _>, words: &str| {
        peer.update(session, chunk(version, "a1", "agent_message_chunk", words))
    };
    let mut stop = "end_turn";
    let word = if text.contains("orchestrator task: ") {
        "orchestrate"
    } else {
        text.split_whitespace().next().unwrap_or_default()
    };
    match word {
        "orchestrate" => {
            let after = |marker: &str| {
                text.split(marker)
                    .nth(1)
                    .and_then(|rest| rest.split_whitespace().next())
                    .unwrap_or("")
                    .to_owned()
            };
            let card = after("card_id: ").parse::<i64>().unwrap_or(1);
            let answer = match after("orchestrator task: ").as_str() {
                "plan" => {
                    json!({"title": "Export", "items": [{"title": "Parse flags"}, {"title": "Write the file"}]})
                }
                "assign" => json!({"card_id": card, "agent": "claude-code", "reason": "fits",
                                   "confidence": if text.contains("UNSURE") { 30 } else { 90 }}),
                _ => json!({"groups": []}),
            };
            say(peer, &format!("```json\n{answer}\n```"));
        }
        "plan" => {
            let entries = json!([
                {"content": "Read it", "priority": "high", "status": "completed"},
                {"content": "Change it", "priority": "high", "status": "in_progress"},
                {"content": "Test it", "priority": "low", "status": "pending"}]);
            if version >= 2 {
                peer.update(session, json!({"sessionUpdate": "plan_update", "plan": {"type": "items", "planId": "p", "entries": entries}}));
            } else {
                peer.update(
                    session,
                    json!({"sessionUpdate": "plan", "entries": entries}),
                );
            }
            say(peer, "planned");
        }
        "steps" => {
            let path = text
                .split_whitespace()
                .nth(1)
                .unwrap_or("/tmp/none")
                .to_owned();
            let old = std::fs::read_to_string(&path).unwrap_or_default();
            let (first, rest) = old.split_once('\n').unwrap_or((&old, ""));
            let new = format!("{}\n{rest}", first.to_uppercase());
            peer.update(
                session,
                json!({"sessionUpdate": "plan", "entries": [
                {"content": "Read it", "priority": "high", "status": "completed"},
                {"content": "Change it", "priority": "high", "status": "in_progress"},
                {"content": "Test it", "priority": "low", "status": "pending"}]}),
            );
            say(peer, "I will read the file, then change its first line.");
            peer.update(session, json!({"sessionUpdate": "tool_call", "toolCallId": "r1", "title": "read",
                "kind": "read", "status": "completed", "locations": [{"path": path}],
                "content": [{"type": "content", "content": {"type": "text", "text": "212 lines"}}]}));
            peer.update(
                session,
                json!({"sessionUpdate": "tool_call", "toolCallId": "q1",
                "title": "cargo check -p vyne-core", "kind": "execute", "status": "pending"}),
            );
            let tool = json!({"toolCallId": "e1", "title": "edit", "kind": "edit", "status": "pending",
                "locations": [{"path": path, "line": 1}],
                "content": [{"type": "diff", "path": path, "oldText": old, "newText": new}]});
            let options = json!([
                {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"}]);
            match peer.ask(
                "session/request_permission",
                json!({"sessionId": session, "options": options, "toolCall": tool}),
            ) {
                Some(Ok(answer)) => {
                    let outcome = answer["outcome"]["optionId"]
                        .as_str()
                        .unwrap_or("cancelled")
                        .to_owned();
                    say(peer, &format!("outcome: {outcome}"));
                }
                _ => stop = "cancelled",
            }
        }
        "ask" => {
            if version >= 2 {
                state(peer, session, "requires_action", None);
            }
            let options = json!([
                {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "always", "name": "Always", "kind": "allow_always"},
                {"optionId": "no", "name": "Deny", "kind": "reject_once"}]);
            let params = if version >= 2 {
                json!({"sessionId": session, "title": "Run cargo test?", "options": options,
                       "subject": {"type": "command", "command": "cargo test", "cwd": "/tmp"}})
            } else {
                json!({"sessionId": session, "options": options,
                       "toolCall": {"toolCallId": "t1", "title": "Run cargo test", "kind": "execute",
                                    "rawInput": {"command": "cargo test"}}})
            };
            match peer.ask("session/request_permission", params) {
                Some(Ok(answer)) => {
                    let outcome = answer["outcome"]["optionId"]
                        .as_str()
                        .or(answer["outcome"]["outcome"].as_str())
                        .unwrap_or("?")
                        .to_owned();
                    say(peer, &format!("outcome: {outcome}"));
                }
                _ => stop = "cancelled",
            }
        }
        "edit" => {
            let diff = if version >= 2 {
                json!({"type": "diff", "changes": [{"operation": "modify", "path": "/tmp/x.rs"}],
                       "patch": {"format": "git_patch", "text": "@@ -1 +1 @@\n-a\n+b\n"}})
            } else {
                json!({"type": "diff", "path": "/tmp/x.rs", "oldText": "a\nb\nc\nd\ne\n", "newText": "A\nb\nc\nd\nE\n"})
            };
            let options = json!([
                {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"}]);
            let tool = json!({"toolCallId": "e1", "title": "Edit x.rs", "kind": "edit", "status": "pending", "content": [diff]});
            let params = if version >= 2 {
                json!({"sessionId": session, "title": "Edit x.rs?", "options": options, "subject": {"type": "tool_call", "toolCall": tool}})
            } else {
                json!({"sessionId": session, "options": options, "toolCall": tool})
            };
            match peer.ask("session/request_permission", params) {
                Some(Ok(answer)) => {
                    let outcome = answer["outcome"]["optionId"]
                        .as_str()
                        .unwrap_or("cancelled")
                        .to_owned();
                    say(peer, &format!("outcome: {outcome}"));
                }
                _ => stop = "cancelled",
            }
        }
        "write" => {
            let path = text.split_whitespace().nth(1).unwrap_or("/tmp/none");
            let answer = peer.ask(
                "fs/write_text_file",
                json!({"sessionId": session, "path": path, "content": "A\nb\nc\nd\nE\n"}),
            );
            let said = match answer {
                Some(Ok(_)) => "written".to_owned(),
                Some(Err(error)) => format!("refused: {}", error["message"].as_str().unwrap_or("")),
                None => "cancelled".to_owned(),
            };
            say(peer, &said);
        }
        "read" => {
            let path = text.split_whitespace().nth(1).unwrap_or("/tmp/none");
            let said = match peer.ask(
                "fs/read_text_file",
                json!({"sessionId": session, "path": path}),
            ) {
                Some(Ok(answer)) => format!("read: {}", answer["content"].as_str().unwrap_or("")),
                Some(Err(error)) => format!("refused: {}", error["message"].as_str().unwrap_or("")),
                None => "cancelled".to_owned(),
            };
            say(peer, &said);
        }
        "run" => {
            let created = peer.ask(
                "terminal/create",
                json!({"sessionId": session, "command": "echo", "args": ["hi"]}),
            );
            let said = match created {
                Some(Ok(answer)) => {
                    let terminal = answer["terminalId"].clone();
                    let _ = peer.ask(
                        "terminal/wait_for_exit",
                        json!({"sessionId": session, "terminalId": terminal}),
                    );
                    let output = peer.ask(
                        "terminal/output",
                        json!({"sessionId": session, "terminalId": terminal}),
                    );
                    format!(
                        "ran: {}",
                        output
                            .and_then(Result::ok)
                            .map_or(String::new(), |o| o["output"]
                                .as_str()
                                .unwrap_or("")
                                .trim()
                                .to_owned())
                    )
                }
                Some(Err(error)) => format!("refused: {}", error["message"].as_str().unwrap_or("")),
                None => "cancelled".to_owned(),
            };
            say(peer, &said);
        }
        // v2: the agent changes a file itself and reports the diff of what it did.
        "wrote" => {
            let path = text.split_whitespace().nth(1).unwrap_or("/tmp/none");
            let _ = std::fs::write(path, "changed by the agent\n");
            peer.update(
                session,
                json!({"sessionUpdate": "tool_call_update", "toolCallId": "w1",
                "title": "Write", "kind": "edit", "status": "completed",
                "content": [{"type": "diff", "changes": [{"operation": "modify", "path": path}]}]}),
            );
            say(peer, "wrote");
        }
        // The process ends in the middle of the turn, as a crashed agent does.
        "die" => std::process::exit(1),
        "json" => say(peer, "Here it is: {\"answer\": 42}"),
        // A review: comments on lines of the diff it was given (one of them not on any).
        "Review" => say(
            peer,
            "```json\n[{\"path\": \"src/lib.rs\", \"line\": 2, \"side\": \"RIGHT\", \"body\": \"This returns 1 now: is that meant?\"}, {\"path\": \"src/lib.rs\", \"line\": 99, \"body\": \"nowhere\"}]\n```",
        ),
        "loop" => {
            loop {
                match peer.read() {
                    Some(m) if m["method"] == "session/cancel" => break,
                    None => return,
                    _ => {}
                }
            }
            stop = "cancelled";
        }
        _ => say(peer, "hello"),
    }
    if version >= 2 {
        state(peer, session, "idle", Some(stop));
    } else {
        peer.result(id, json!({"stopReason": stop}));
    }
}
