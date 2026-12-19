//! The board's MCP server, over `serde_json` alone, and the stdio relay that `vyne mcp`
//! runs: it is what goes in every agent's MCP config.
//!
//! The server ([`Server`]) speaks JSON-RPC over lines and answers from a [`Backend`]. In
//! the relay ([`relay`]) the backend forwards each tool call to the engine's socket, which
//! it starts if none runs. The tools are the engine's (`board-sync`); this crate only
//! describes them and speaks the protocol.
//!
//! # What was checked (2026-12-02)
//!
//! Against modelcontextprotocol.io, the pages for the lifecycle, versioning, transports,
//! discovery and tools of the specification:
//!
//! - The current revision is **2026-07-28**. It has no `initialize` handshake: every
//!   request carries `_meta["io.modelcontextprotocol/protocolVersion"]` (and
//!   `.../clientInfo`, `.../clientCapabilities`), and the server accepts or rejects each
//!   request alone. A version it does not serve is the error `-32022` with
//!   `data.supported` and `data.requested`. `server/discover` is mandatory and answers
//!   `supportedVersions`, `capabilities`, `_meta["io.modelcontextprotocol/serverInfo"]`
//!   and `instructions`. Results carry `resultType: "complete"`.
//! - Revisions up to **2025-11-25** (also 2025-06-18, 2025-03-26 and 2024-11-05) use the
//!   handshake: `initialize` with `protocolVersion`, answered with the server's own
//!   (the client's if the server serves it), `capabilities` and `serverInfo`; then the
//!   client's `notifications/initialized`; `ping` answers `{}`.
//! - A server may be both, and on stdio a client that serves both probes with
//!   `server/discover` and falls back to `initialize` on any error that is not a modern
//!   one. So this server is dual-era: `-32601` for `server/discover` on a legacy client
//!   is a plain method-not-found, which is what the probe falls back on.
//! - `tools/list` answers `tools`, each with `name`, `description` and a JSON Schema
//!   `inputSchema` of `type: "object"`. `tools/call` takes `name` and `arguments` and
//!   answers `content` (`{type:"text", text}` items), `isError`, and optionally
//!   `structuredContent`. A failure the agent can act on is a result with
//!   `isError: true`, not a protocol error; an unknown tool is `-32602`.
//! - stdio: one JSON message per line, no embedded newlines, in both directions; the
//!   server writes only messages to standard output and logs to standard error.
//!
//! Not used: prompts, resources, logging, sampling, elicitation, tasks and pagination.
//! The HTTP transport is [`http`] (M46), off until `vyne mcp --http` is run.

pub mod http;
pub mod relay;

use serde_json::{Map, Value, json};

/// The revision without a handshake.
pub const MODERN: &str = "2026-07-28";

/// The revisions with one, newest first.
pub const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_KEY: &str = "io.modelcontextprotocol/clientInfo";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

const INSTRUCTIONS: &str = "Vyne Board syncs coding agents on one project. Call sync_start first: \
it returns what the project already knows. Then call next_work, claim a card before working on \
it, report each step with report_step, ask the user with ask_user (never wait for the answer: \
read it in next_work), and finish with complete_card or fail_card.";

/// What answers a tool call. The error is the words an agent can act on.
pub trait Backend {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String>;
}

/// A closure is a backend, which is how the server runs in process: over the engine's own
/// `call`, with the caller adding the session the way the relay does.
impl<F: FnMut(&str, Value) -> Result<Value, String>> Backend for F {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        self(tool, args)
    }
}

/// The agents' tools, as `tools/list` says them. `session_id` is not among their
/// arguments: the relay knows the session of its connection, and adds it.
pub fn tools() -> Vec<Value> {
    fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
            },
        })
    }
    let text = |what: &str| json!({ "type": "string", "description": what });
    let number = |what: &str| json!({ "type": "integer", "description": what });
    let files = json!({
        "type": "array",
        "items": { "type": "string" },
        "description": "Files or directories, relative to the project, that you work on.",
    });
    vec![
        tool(
            "sync_start",
            "Start (or restart) your session. Returns your session, the project's knowledge, \
             and any card you already hold. Call it first, and again if a tool says the \
             session has ended.",
            json!({
                "agent": text("Your kind of agent, such as claude-code. Defaults to the client's name."),
                "model": text("The model you run on."),
                "cwd": text("Your working directory. Defaults to the relay's."),
                "project": text("The project's id (its root). Defaults to the one holding cwd."),
            }),
            &[],
        ),
        tool(
            "next_work",
            "Cards assigned to your kind of agent that nobody holds (with the orchestrator off, \
             also queued cards nobody was given: claiming one makes it yours), the cards you \
             hold, and the user's answers to your questions. Each card carries `attachments` the user \
             gave it: images and files as absolute paths to open, texts, and links: read them \
             before you start.",
            json!({}),
            &[],
        ),
        tool(
            "claim",
            "Take a card before working on it. Fails if it is held or not assigned to your \
             kind of agent. Says which other cards touch the same files, and gives the card \
             with its `attachments` (images and files as absolute paths, texts, links).",
            json!({ "card_id": number("The card."), "files": files }),
            &["card_id"],
        ),
        tool(
            "release",
            "Give a card back without finishing it.",
            json!({ "card_id": number("The card.") }),
            &["card_id"],
        ),
        tool(
            "get_context",
            "The knowledge that bears on the cards and files you hold, the project's conventions, issues and decisions, the cards you hold and the answers to your questions.",
            json!({}),
            &[],
        ),
        tool(
            "search_knowledge",
            "Search the project's decisions, conventions, features, notes and known issues.",
            json!({ "query": text("Words to look for."), "limit": number("At most this many (50).") }),
            &["query"],
        ),
        tool(
            "record_knowledge",
            "Record something the next agent should know.",
            json!({
                "kind": { "type": "string", "enum": ["decision", "convention", "implemented_feature", "module_note", "known_issue"] },
                "title": text("A short title."),
                "body": text("What to know."),
                "card_id": number("The card it came from, if any."),
                "files": files,
                "supersedes": number("The id of an entry this one replaces: it is no longer found or handed out."),
            }),
            &["kind", "title", "body"],
        ),
        tool(
            "report_status",
            "Say in a line what you are doing now, so the board shows it. Only for an agent \
             the board started.",
            json!({ "status": text("What you are doing now.") }),
            &["status"],
        ),
        tool(
            "report_step",
            "Report a step of the card you hold, so the board shows progress.",
            json!({
                "card_id": number("The card."),
                "title": text("What the step is."),
                "detail": text("More about it."),
                "kind": { "type": "string", "enum": ["edit", "command", "test", "visual"] },
                "status": { "type": "string", "enum": ["running", "done", "failed"] },
                "files": files,
            }),
            &["card_id", "title", "kind"],
        ),
        tool(
            "attach_screenshot",
            "Attach a screenshot, by its absolute path, to a visual step of the card you hold.",
            json!({
                "card_id": number("The card."),
                "path": text("Absolute path of an image file."),
                "title": text("What it shows."),
            }),
            &["card_id", "path"],
        ),
        tool(
            "ask_user",
            "Ask the user a question about the card you hold. It returns at once: do other \
             work, and read the answer in next_work.",
            json!({ "card_id": number("The card."), "question": text("The question.") }),
            &["card_id", "question"],
        ),
        tool(
            "complete_card",
            "Finish the card you hold. On a goal's node, give a handoff: the interfaces made, \
             the decisions taken, the files changed, and anything the nodes after yours must \
             know. They get it in get_context. The goal's master then checks the work, or the \
             user where the node is marked for their review: the answer says who.",
            json!({ "card_id": number("The card."), "summary": text("What was done."),
                    "handoff": text("What the nodes after yours must know.") }),
            &["card_id"],
        ),
        tool(
            "fail_card",
            "Give up on the card you hold, saying why. The user may retry it.",
            json!({ "card_id": number("The card."), "reason": text("Why it failed.") }),
            &["card_id", "reason"],
        ),
        tool(
            "report_new_work",
            "On a goal's node: work you found that is not your node's. The goal's master \
             decides whether it becomes a node.",
            json!({ "card_id": number("Your node."), "title": text("The work."),
                    "why": text("Why it is needed."), "files": files }),
            &["card_id", "title", "why"],
        ),
        tool(
            "update_from_goal",
            "On a goal's node: bring what other nodes merged into the goal since you started \
             into your worktree. A conflict is aborted and its files named.",
            json!({ "card_id": number("Your node.") }),
            &["card_id"],
        ),
    ]
}

/// The tools only the orchestrator is offered (M42): `submit_plan`, `assign` and
/// `propose_rule`. Their input schemas are `board-core`'s, which `board-sync` checks every
/// call against. A server made with [`Server::for_orchestrator`] lists them after the
/// agents' tools; the engine refuses them from any session that is not the orchestrator's.
pub fn orchestrator_tools() -> Vec<Value> {
    let tool = |name: &str, description: &str, schema: Value| json!({ "name": name, "description": description, "inputSchema": schema });
    vec![
        tool(
            "submit_plan",
            "Submit a plan: a deliverable and its ordered items. It waits for the user's \
             approval, and only then becomes cards. Each item's `after` lists the items (by \
             their place, from 0) that must be done first; leave it out and an item follows \
             the one before it, give [] for one that can start at once. Each card is done by \
             its own agent session, started for it when what it needs is done.",
            board_core::plan_schema(),
        ),
        tool(
            "assign",
            "Assign a queued card to an agent, with the reason, your confidence in percent and \
             the alternatives. Below the user's threshold the card goes to the user instead.",
            board_core::assign_schema(),
        ),
        tool(
            "propose_rule",
            "Suggest a routing rule, with the evidence for it. It is only a suggestion: the \
             user decides whether it ever applies.",
            board_core::rule_schema(),
        ),
    ]
}

/// The tools a goal's master is offered besides the agents' (M53). The engine refuses them
/// from any session that is not bound to a master run.
pub fn master_tools() -> Vec<Value> {
    let mut tools = vec![json!({
        "name": "submit_plan",
        "description": "Propose your goal's graph: its nodes, in order. Give each node a title, \
             its detail, the files it will change, and `agent` (and `model`) for the worker \
             that should do it. Each node's `after` lists the nodes (by their place, from 0) \
             that must be done first; leave it out and a node follows the one before it, give \
             [] for one that can start at once. You accept each node's work yourself, and what \
             needs it then starts, so set `user_review` on the node before any step that leaves \
             this machine or cannot be undone (push, deploy, migration, deleting data): that \
             one waits for the user. At most 40 nodes, and no cycles. The graph \
             waits for the user's approval; if it is sent back, plan again with the note.",
        "inputSchema": board_core::plan_schema(),
    })];
    let node = json!({"type": "integer", "description": "the node's id"});
    let reason = json!({"type": "string", "description": "why: kept in the log as your decision"});
    let text = |what: &str| json!({"type": "string", "description": what});
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name": name, "description": description, "inputSchema": {
            "type": "object", "properties": properties, "required": required,
            "additionalProperties": false}})
    };
    let new_node = json!({"type": "object", "properties": {
        "title": text("what it does"), "detail": text("how, and what done means"),
        "files": {"type": "array", "items": {"type": "string"}},
        "kind": {"type": "string", "enum": ["work", "check"]},
        "needs": {"type": "array", "items": {"type": "integer"},
                  "description": "ids of the goal's nodes it needs"},
        "after": {"type": "array", "items": {"type": "integer"},
                  "description": "nodes added before it in this call that it needs, by place from 0"},
        "agent": text("the worker agent: claude-code, codex, ..."), "model": text("its model"),
        "user_review": {"type": "boolean", "description": "the user reviews it, and not you"}},
        "required": ["title"], "additionalProperties": false});
    tools.extend([
        tool(
            "swarm_state",
            "Everything about your goal now: its nodes with their status, \
             needs, attempt and review note; every run with its live state and last status; \
             open questions; messages; whether the user holds you; and each node's `reviewer`, \
             who accepts it: you (`master`) or the `user`.",
            json!({}),
            &[],
        ),
        tool(
            "wait_events",
            "Wait, up to wait_secs (at most 60), for what happened in your \
             goal since you last asked: nodes finishing, failing, asking, new work, messages \
             and the user's actions. Nothing is missed across a restart: the place you have \
             read to is kept. Call it again whenever you have dealt with what it gave.",
            json!({"wait_secs": {"type": "integer", "minimum": 0, "maximum": 60}}),
            &[],
        ),
        tool(
            "worker_output",
            "The last lines of a worker's screen.",
            json!({"node": node, "lines": {"type": "integer", "minimum": 1, "maximum": 400}}),
            &["node"],
        ),
        tool(
            "assign_node",
            "Choose the agent (and model) that works a node that has not \
             started.",
            json!({"node": node, "agent": text("claude-code, codex, ..."),
             "model": text("its model"), "reason": reason}),
            &["node", "agent", "reason"],
        ),
        tool(
            "revise_graph",
            "Change the graph: add nodes, remove (cancel) nodes that are not \
             running or done, set what nodes need (`needs`: {\"<node id>\": [ids]}), and mark \
             nodes for the user's review (`user_review`: [ids]): mark the node before any step \
             that leaves this machine or cannot be undone (push, deploy, migration, deleting \
             data). Only the user takes a mark off, removes a marked node or has another stop \
             waiting on it. All or nothing.",
            json!({"add": {"type": "array", "items": new_node},
             "remove": {"type": "array", "items": {"type": "integer"}},
             "needs": {"type": "object", "additionalProperties":
                 {"type": "array", "items": {"type": "integer"}}},
             "user_review": {"type": "array", "items": {"type": "integer"},
                 "description": "ids of nodes to mark for the user's review"},
             "reason": reason}),
            &["reason"],
        ),
        tool(
            "accept_node",
            "Accept a node that waits for review: its work is merged into the goal's branch \
             and what needs it can start. Check the work first (its worktree's changes, its \
             tests), not only what the worker says. For a node whose `reviewer` is the user, \
             your verdict is shown to them as a recommendation instead.",
            json!({"node": node, "reason": reason}),
            &["node", "reason"],
        ),
        tool(
            "send_back",
            "Send a node that waits for review back, with a note for its next \
             run.",
            json!({"node": node, "note": text("what to change"), "reason": reason}),
            &["node", "note", "reason"],
        ),
        tool(
            "answer_worker",
            "Answer the question a worker asked; it is typed into its \
             terminal.",
            json!({"node": node, "answer": text("the answer"), "reason": reason}),
            &["node", "answer", "reason"],
        ),
        tool(
            "escalate",
            "Pass a worker's question, or one of your own, to the user.",
            json!({"node": node, "question": text("what the user should decide"),
             "reason": reason}),
            &["node", "question", "reason"],
        ),
        tool(
            "message_worker",
            "Say something to a worker: it is typed into its terminal.",
            json!({"node": node, "body": text("the message"), "reason": reason}),
            &["node", "body", "reason"],
        ),
        tool(
            "pause_worker",
            "Pause a worker's agent.",
            json!({"node": node, "reason": reason}),
            &["node", "reason"],
        ),
        tool(
            "resume_worker",
            "Resume a paused worker's agent.",
            json!({"node": node, "reason": reason}),
            &["node", "reason"],
        ),
        tool(
            "stop_worker",
            "Ask a worker's agent to quit. Its worktree is kept; its node is \
             then ready to be worked again (the default) or failed.",
            json!({"node": node, "then": {"type": "string", "enum": ["ready", "failed"]},
             "reason": reason}),
            &["node", "reason"],
        ),
        tool(
            "retry_node",
            "Have a failed or blocked node worked again, with a note for its next run: how to \
             fix a merge conflict, say (its run calls update_from_goal).",
            json!({"node": node, "note": text("what to do differently"), "reason": reason}),
            &["node", "note", "reason"],
        ),
        tool(
            "complete_goal",
            "End the goal once every node is done, with a summary; the user \
             then merges its branch.",
            json!({"summary": text("what was done"),
             "reason": reason}),
            &["summary", "reason"],
        ),
    ]);
    tools
}

fn error(id: &Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({ "code": code, "message": message });
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

fn answer(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The MCP server: one per connection.
pub struct Server<B> {
    backend: B,
    /// What the client calls itself, which an agent's kind defaults to.
    client: Option<String>,
    /// Whether the orchestrator's tools are offered too.
    orchestrator: bool,
    /// Whether a goal's master's tools are offered too.
    master: bool,
    /// Other tools in place of the board's, and what is said of them.
    other: Option<(Vec<Value>, &'static str)>,
}

impl<B: Backend> Server<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            client: None,
            orchestrator: false,
            master: false,
            other: None,
        }
    }

    /// A server of other tools than the board's, such as the editor's own.
    pub fn with_tools(backend: B, tools: Vec<Value>, instructions: &'static str) -> Self {
        Self {
            other: Some((tools, instructions)),
            ..Self::new(backend)
        }
    }

    fn server_info(&self) -> Value {
        let mut info = server_info();
        if self.other.is_some() {
            info["name"] = json!("vyne-editor");
            info["title"] = json!("Vyne");
        }
        info
    }

    fn instructions(&self) -> &'static str {
        self.other.as_ref().map_or(INSTRUCTIONS, |(_, said)| said)
    }

    /// A server that also offers the orchestrator-only tools, for the orchestrator's own
    /// connection (the in-process one, with a closure over the engine as its backend).
    pub fn for_orchestrator(backend: B) -> Self {
        Self {
            orchestrator: true,
            ..Self::new(backend)
        }
    }

    /// Offers the master's tools too, when `master` (`VYNE_BOARD_ROLE=master`, M53).
    pub fn with_master(mut self, master: bool) -> Self {
        self.master = master;
        self
    }

    fn offered(&self) -> Vec<Value> {
        if let Some((tools, _)) = &self.other {
            return tools.clone();
        }
        let mut all = tools();
        if self.orchestrator {
            all.extend(orchestrator_tools());
        } else if self.master {
            all.extend(master_tools());
        }
        all
    }

    pub fn backend(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Answers one line, or says nothing for a notification.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let reply = match serde_json::from_str::<Value>(line) {
            Err(_) => Some(error(&Value::Null, -32700, "parse error", None)),
            Ok(Value::Object(message)) => self.handle(&message),
            Ok(_) => Some(error(
                &Value::Null,
                -32600,
                "send one JSON-RPC message per line",
                None,
            )),
        };
        reply.map(|reply| reply.to_string())
    }

    fn handle(&mut self, message: &Map<String, Value>) -> Option<Value> {
        // No id: a notification, which is never answered (`notifications/initialized`,
        // `notifications/cancelled`).
        let id = message.get("id")?.clone();
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // A response to something we never asked.
            return None;
        };
        let empty = Value::Object(Map::new());
        let params = message.get("params").unwrap_or(&empty);
        let meta = params.get("_meta");
        let modern = meta.and_then(|meta| meta.get(VERSION_KEY));
        if let Some(requested) = modern {
            if requested.as_str() != Some(MODERN) {
                let data = json!({ "supported": [MODERN], "requested": requested });
                return Some(error(
                    &id,
                    -32022,
                    "Unsupported protocol version",
                    Some(data),
                ));
            }
            let info = meta.and_then(|meta| meta.get(CLIENT_KEY));
            self.remember(info);
        }
        let result = match method {
            "initialize" => {
                self.remember(params.get("clientInfo"));
                let asked = params.get("protocolVersion").and_then(Value::as_str);
                let version = asked.filter(|v| LEGACY.contains(v)).unwrap_or(LEGACY[0]);
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": self.server_info(),
                    "instructions": self.instructions(),
                })
            }
            "ping" => json!({}),
            "server/discover" if modern.is_some() => json!({
                "resultType": "complete",
                "supportedVersions": [MODERN],
                "capabilities": { "tools": {} },
                "_meta": { SERVER_KEY: self.server_info() },
                "instructions": self.instructions(),
                "ttlMs": 3_600_000,
                "cacheScope": "public",
            }),
            "tools/list" => json!({ "tools": self.offered() }),
            "tools/call" => match self.call(params) {
                Ok(result) => result,
                Err(reason) => return Some(error(&id, -32602, &reason, None)),
            },
            other => {
                return Some(error(
                    &id,
                    -32601,
                    &format!("method not found: {other}"),
                    None,
                ));
            }
        };
        let mut result = result;
        if modern.is_some() && method != "server/discover" {
            result["resultType"] = json!("complete");
        }
        Some(answer(&id, result))
    }

    fn remember(&mut self, info: Option<&Value>) {
        let name = info
            .and_then(|info| info.get("name"))
            .and_then(Value::as_str);
        if let Some(name) = name {
            self.client = Some(name.to_owned());
        }
    }

    /// A `tools/call`: the protocol's error if the call is malformed, else a result,
    /// which says `isError` if the tool refused.
    fn call(&mut self, params: &Value) -> Result<Value, String> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or("tools/call needs a name")?;
        if !self.offered().iter().any(|tool| tool["name"] == name) {
            return Err(format!("unknown tool: {name}"));
        }
        let mut args = match params.get("arguments") {
            None | Some(Value::Null) => Value::Object(Map::new()),
            Some(args @ Value::Object(_)) => args.clone(),
            Some(_) => return Err("arguments must be an object".to_owned()),
        };
        // Codex calls itself `codex-mcp-client`; its cards and hooks are `codex`'s.
        if name == "sync_start"
            && self.client.as_deref() == Some("codex-mcp-client")
            && args["agent"]
                .as_str()
                .is_none_or(|agent| agent.to_ascii_lowercase().starts_with("codex"))
        {
            args["agent"] = json!("codex");
        }
        if name == "sync_start"
            && args.get("agent").is_none()
            && let Some(client) = &self.client
        {
            args["agent"] = json!(client);
        }
        Ok(match self.backend.call(name, args) {
            Ok(value) => {
                let mut result = json!({
                    "content": [{ "type": "text", "text": value.to_string() }],
                    "isError": false,
                });
                if value.is_object() {
                    result["structuredContent"] = value;
                }
                result
            }
            Err(why) => json!({
                "content": [{ "type": "text", "text": why }],
                "isError": true,
            }),
        })
    }
}

fn server_info() -> Value {
    json!({ "name": "vyne-board", "title": "Vyne Board", "version": env!("CARGO_PKG_VERSION") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        calls: Vec<(String, Value)>,
    }

    impl Backend for Fake {
        fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
            self.calls.push((tool.to_owned(), args));
            match tool {
                "claim" => Err("the card is held by another session".to_owned()),
                _ => Ok(json!({ "ok": true })),
            }
        }
    }

    fn ask(server: &mut Server<Fake>, request: Value) -> Value {
        let line = server.handle_line(&request.to_string()).unwrap();
        assert!(!line.contains('\n'), "one line per message");
        serde_json::from_str(&line).unwrap()
    }

    #[test]
    fn a_legacy_client_initializes_and_is_answered_in_its_own_revision_if_served() {
        for (asked, answered) in [
            ("2025-11-25", "2025-11-25"),
            ("2025-03-26", "2025-03-26"),
            ("2024-11-05", "2024-11-05"),
            ("2099-01-01", "2025-11-25"),
        ] {
            let mut server = Server::new(Fake::default());
            let said = ask(
                &mut server,
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                    "protocolVersion": asked, "capabilities": {},
                    "clientInfo": {"name": "claude-code", "version": "1"}}}),
            );
            assert_eq!(said["result"]["protocolVersion"], answered);
            assert_eq!(said["result"]["serverInfo"]["name"], "vyne-board");
            assert!(said["result"]["capabilities"]["tools"].is_object());
            assert!(said["result"].get("resultType").is_none());
            assert_eq!(
                server.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
                None
            );
            assert_eq!(
                ask(&mut server, json!({"jsonrpc":"2.0","id":2,"method":"ping"}))["result"],
                json!({})
            );
        }
    }

    #[test]
    fn a_modern_client_discovers_and_calls_with_its_version_on_each_request() {
        let mut server = Server::new(Fake::default());
        let meta = json!({ VERSION_KEY: MODERN, CLIENT_KEY: {"name": "codex", "version": "1"}, "io.modelcontextprotocol/clientCapabilities": {} });
        let said = ask(
            &mut server,
            json!({"jsonrpc":"2.0","id":"d","method":"server/discover","params":{"_meta": meta}}),
        );
        assert_eq!(said["id"], "d");
        assert_eq!(said["result"]["supportedVersions"], json!([MODERN]));
        assert_eq!(said["result"]["_meta"][SERVER_KEY]["name"], "vyne-board");

        let listed = ask(
            &mut server,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta": meta}}),
        );
        assert_eq!(listed["result"]["resultType"], "complete");

        let called = ask(
            &mut server,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                "_meta": meta, "name": "sync_start", "arguments": {}}}),
        );
        assert_eq!(called["result"]["resultType"], "complete");
        assert_eq!(called["result"]["structuredContent"], json!({"ok": true}));
        // The client's name is the agent's kind unless the call says another.
        assert_eq!(server.backend().calls[0].1["agent"], "codex");
        // Codex's own client name is the Board's `codex`.
        server.remember(Some(&json!({"name": "codex-mcp-client"})));
        let params = json!({"name": "sync_start", "arguments": {"cwd": "/p"}});
        server.call(&params).unwrap();
        assert_eq!(server.backend().calls.last().unwrap().1["agent"], "codex");
    }

    #[test]
    fn a_modern_request_of_a_version_not_served_is_refused_with_what_is() {
        let mut server = Server::new(Fake::default());
        let said = ask(
            &mut server,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta": {VERSION_KEY: "1900-01-01"}}}),
        );
        assert_eq!(said["error"]["code"], -32022);
        assert_eq!(said["error"]["data"]["supported"], json!([MODERN]));
        assert_eq!(said["error"]["data"]["requested"], "1900-01-01");
    }

    #[test]
    fn a_legacy_client_probing_with_discover_gets_method_not_found_to_fall_back_on() {
        let mut server = Server::new(Fake::default());
        let said = ask(
            &mut server,
            json!({"jsonrpc":"2.0","id":1,"method":"server/discover"}),
        );
        assert_eq!(said["error"]["code"], -32601);
    }

    #[test]
    fn the_tools_are_the_agents_tools_and_each_has_an_object_schema() {
        let names: Vec<String> = tools()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            names,
            [
                "sync_start",
                "next_work",
                "claim",
                "release",
                "get_context",
                "search_knowledge",
                "record_knowledge",
                "report_status",
                "report_step",
                "attach_screenshot",
                "ask_user",
                "complete_card",
                "fail_card",
                "report_new_work",
                "update_from_goal"
            ]
        );
        for tool in tools() {
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert!(tool["description"].as_str().unwrap().len() > 10);
            assert!(
                tool["inputSchema"]["properties"]
                    .get("session_id")
                    .is_none()
            );
        }
    }

    #[test]
    fn the_orchestrators_tools_are_offered_to_its_own_server_only() {
        let names = |server: &mut Server<Fake>| -> Vec<String> {
            let said = ask(
                server,
                json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
            );
            said["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_owned())
                .collect()
        };
        let call = |server: &mut Server<Fake>, tool: &str| {
            ask(
                server,
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
                    "params":{"name": tool, "arguments": {"title": "t"}}}),
            )
        };
        let mut agents = Server::new(Fake::default());
        let mut orchestrator = Server::for_orchestrator(Fake::default());
        for tool in ["submit_plan", "assign", "propose_rule"] {
            assert!(!names(&mut agents).contains(&tool.to_owned()), "{tool}");
            assert!(
                names(&mut orchestrator).contains(&tool.to_owned()),
                "{tool}"
            );
            assert_eq!(call(&mut agents, tool)["error"]["code"], -32602, "{tool}");
            assert_eq!(
                call(&mut orchestrator, tool)["result"]["isError"],
                false,
                "{tool}"
            );
        }
        assert_eq!(names(&mut orchestrator).len(), names(&mut agents).len() + 3);
        assert_eq!(orchestrator.backend().calls.len(), 3);
        // A master is offered submit_plan, and not the orchestrator's assign.
        let mut master = Server::new(Fake::default()).with_master(true);
        assert!(names(&mut master).contains(&"submit_plan".to_owned()));
        assert!(!names(&mut master).contains(&"assign".to_owned()));
        assert_eq!(call(&mut master, "submit_plan")["result"]["isError"], false);
    }

    #[test]
    fn a_refusal_of_a_tool_is_a_result_and_a_malformed_call_is_an_error() {
        let mut server = Server::new(Fake::default());
        let call = |name: Value, arguments: Value| json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name": name, "arguments": arguments}});
        let refused = ask(&mut server, call(json!("claim"), json!({"card_id": 1})));
        assert_eq!(refused["result"]["isError"], true);
        assert!(
            refused["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("held")
        );
        for (name, arguments, why) in [
            (json!("nope"), json!({}), "unknown tool"),
            (json!(7), json!({}), "needs a name"),
            (json!("claim"), json!([1]), "must be an object"),
        ] {
            let said = ask(&mut server, call(name, arguments));
            assert_eq!(said["error"]["code"], -32602);
            assert!(said["error"]["message"].as_str().unwrap().contains(why));
        }
    }

    #[test]
    fn what_is_not_a_request_is_answered_or_ignored_as_the_protocol_says() {
        let mut server = Server::new(Fake::default());
        let said: Value = serde_json::from_str(&server.handle_line("{nope").unwrap()).unwrap();
        assert_eq!(said["error"]["code"], -32700);
        let said: Value = serde_json::from_str(&server.handle_line("[1]").unwrap()).unwrap();
        assert_eq!(said["error"]["code"], -32600);
        // A response from the client, which nothing waits for.
        assert_eq!(
            server.handle_line(r#"{"jsonrpc":"2.0","id":9,"result":{}}"#),
            None
        );
        let said = ask(
            &mut server,
            json!({"jsonrpc":"2.0","id":3,"method":"prompts/list"}),
        );
        assert_eq!(said["error"]["code"], -32601);
    }
}
