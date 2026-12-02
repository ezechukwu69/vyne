//! ACP version 2 (Preview), as Vyne serves it. Checked against `schema/v2/schema.json`
//! and the migration guide on 2026-12-02 (see the crate's docs).
//!
//! The answer to `session/prompt` only says the prompt was accepted; the turn ends with an
//! idle `state_update`. The agent owns its files and terminals, so Vyne serves neither: it
//! shows `terminal_update` and `terminal_output_chunk` read-only and lists the files it
//! says it changed, for the editor to reload. Modes are config options. A session comes back with `session/resume`. A tool
//! call begins with its first `tool_call_update`, and every update patches: a field left
//! out is unchanged, `null` clears it, a value replaces it, chunks append.
//!
//! # Files the agent changes itself
//!
//! Checked on 2026-12-02 against every method and `sessionUpdate` kind of
//! `schema/v2/schema.json`: there is **no** file-change or file-watching notification.
//! What v2 has is the `diff` content of a tool call, whose `changes` are authoritative for
//! the affected absolute paths (`add`, `delete`, `modify`, `move`, `copy`; `oldPath` for
//! the last two), and the migration guide asks agents to send no diff until the change is
//! done. So the paths of a `completed` tool call's diff are taken as changed on disk
//! (`State::changed`), once per call. A change an agent reports no diff for, such as by a
//! command it ran, is not seen; the save check on the file's stamp still protects it.

use serde_json::{Value, json};

use crate::model::{
    Ask, AskKind, Entry, FileAsk, FileChange, PlanEntry, Role, State, ToolCall, ToolStatus, Turn,
    short,
};
use crate::v1::{block_text, config_options, options_of};

pub fn new_session_params(cwd: &str, mcp: &[Value]) -> Value {
    json!({"cwd": cwd, "mcpServers": mcp})
}

pub fn resume_params(session: &str, cwd: &str, mcp: &[Value]) -> Value {
    json!({"sessionId": session, "cwd": cwd, "mcpServers": mcp, "replayFrom": {"type": "start"}})
}

pub fn prompt_params(session: &str, blocks: Vec<Value>, key: &str) -> Value {
    json!({"sessionId": session, "prompt": blocks, "idempotencyKey": key})
}

pub fn set_config_params(session: &str, config: &str, value: &str) -> Value {
    json!({"sessionId": session, "configId": config, "type": "id", "value": value})
}

pub fn read_session(state: &mut State, answer: &Value) {
    if let Some(id) = answer["sessionId"].as_str() {
        state.session_id = id.to_owned();
    }
    config_options(state, &answer["configOptions"]);
    state.touch();
}

fn blocks_text(list: &Value) -> String {
    list.as_array()
        .into_iter()
        .flatten()
        .map(block_text)
        .collect::<Vec<_>>()
        .join("")
}

/// A `session/update` notification's parameters.
pub fn update(state: &mut State, params: &Value) {
    let update = &params["update"];
    let id = update["messageId"].as_str().unwrap_or_default();
    match update["sessionUpdate"].as_str().unwrap_or_default() {
        "user_message_chunk" => {
            state.message(Role::User, id, &block_text(&update["content"]), false)
        }
        "agent_message_chunk" => {
            state.message(Role::Agent, id, &block_text(&update["content"]), false)
        }
        "agent_thought_chunk" => {
            state.message(Role::Thought, id, &block_text(&update["content"]), false)
        }
        "user_message" => state.message(Role::User, id, &blocks_text(&update["content"]), true),
        "agent_message" => state.message(Role::Agent, id, &blocks_text(&update["content"]), true),
        "agent_thought" => state.message(Role::Thought, id, &blocks_text(&update["content"]), true),
        "state_update" => state_update(state, update),
        "tool_call_update" => {
            let id = update["toolCallId"].as_str().unwrap_or_default();
            patch_tool(state.tool(id), update);
            report_changes(state, id);
        }
        "tool_call_content_chunk" => {
            let id = update["toolCallId"].as_str().unwrap_or_default();
            content_items(state.tool(id), &json!([update["content"]]), false);
            report_changes(state, id);
        }
        "terminal_update" => {
            let text = update["output"]["data"].as_str().unwrap_or_default();
            let exit = &update["exitStatus"];
            let terminal = update["terminalId"].as_str().unwrap_or_default();
            terminal_text(state, terminal, text, true);
            if !exit.is_null() {
                let code = exit["exitCode"]
                    .as_i64()
                    .map_or("signal".to_owned(), |c| c.to_string());
                terminal_text(state, terminal, &format!("\n[exited: {code}]"), false);
            }
        }
        "terminal_output_chunk" => terminal_text(
            state,
            update["terminalId"].as_str().unwrap_or_default(),
            update["data"].as_str().unwrap_or_default(),
            false,
        ),
        "plan_update" => {
            let plan = &update["plan"];
            state.plan = match plan["type"].as_str() {
                Some("items") => plan["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| PlanEntry {
                        content: e["content"].as_str().unwrap_or_default().to_owned(),
                        status: e["status"].as_str().unwrap_or("pending").to_owned(),
                    })
                    .collect(),
                // A plan written as text is shown as its lines.
                Some("markdown") => plan["content"]
                    .as_str()
                    .unwrap_or_default()
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| PlanEntry {
                        content: l.to_owned(),
                        status: "pending".to_owned(),
                    })
                    .collect(),
                _ => state.plan.clone(),
            };
            state.touch();
        }
        "plan_removed" => {
            state.plan.clear();
            state.touch();
        }
        "config_option_update" => config_options(state, &update["configOptions"]),
        "session_info_update" => {
            if let Some(title) = update["title"].as_str() {
                state.title = title.to_owned();
                state.touch();
            }
        }
        "available_commands_update" => {
            state.commands = update["availableCommands"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["name"].as_str().map(str::to_owned))
                .collect();
            state.touch();
        }
        "notice" => {
            let title = update["title"].as_str().unwrap_or_default();
            let more = update["description"].as_str().unwrap_or_default();
            state.note(format!("{title} {more}").trim().to_owned());
        }
        _ => {}
    }
}

/// Once a tool call is complete, the paths of its diff are files changed on disk.
fn report_changes(state: &mut State, id: &str) {
    let call = state.tool(id);
    if call.reported || call.status != Some(ToolStatus::Done) || call.changes.is_empty() {
        return;
    }
    call.reported = true;
    let paths: Vec<String> = call.changes.iter().map(|c| c.path.clone()).collect();
    for path in paths {
        if !path.is_empty() && !state.changed.contains(&path) {
            state.changed.push(path);
        }
    }
}

fn state_update(state: &mut State, update: &Value) {
    state.turn = match update["state"].as_str() {
        Some("running") => Turn::Running,
        Some("requires_action") => Turn::NeedsYou,
        Some("idle") => {
            let reason = update["stopReason"]
                .as_str()
                .unwrap_or("end_turn")
                .to_owned();
            if reason == "error" {
                let why = update["error"]["message"]
                    .as_str()
                    .unwrap_or("the turn failed");
                state
                    .entries
                    .push(Entry::Note(format!("The turn failed: {why}")));
            }
            Turn::Idle(Some(reason))
        }
        _ => state.turn.clone(),
    };
    state.touch();
}

fn terminal_text(state: &mut State, terminal: &str, text: &str, replace: bool) {
    // The tool call that shows this terminal holds its text.
    for entry in &mut state.entries {
        if let Entry::Tool(call) = entry
            && call.terminal.as_deref() == Some(terminal)
        {
            if replace {
                call.output.clear();
            }
            call.output.push_str(text);
            state.revision += 1;
            return;
        }
    }
}

fn patch_tool(call: &mut ToolCall, update: &Value) {
    let text = |key: &str| update.get(key).filter(|v| !v.is_null());
    if let Some(title) = text("title").or(text("name")).and_then(Value::as_str) {
        call.title = title.to_owned();
    }
    if let Some(kind) = text("kind").and_then(Value::as_str) {
        call.kind = kind.to_owned();
    }
    if let Some(status) = text("status").and_then(Value::as_str) {
        call.status = Some(ToolStatus::read(status));
    }
    if update.get("locations").is_some() {
        call.locations = update["locations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| {
                let path = l["path"].as_str()?;
                Some(match l["line"].as_u64() {
                    Some(line) => format!("{path}:{line}"),
                    None => path.to_owned(),
                })
            })
            .collect();
    }
    if let Some(raw) = text("rawInput") {
        call.input = short(&raw.to_string(), 300);
    }
    if !update["capabilities"]["cancel"].is_null() {
        call.cancellable = true;
    }
    if update.get("content").is_some() {
        call.changes.clear();
        call.output.clear();
        content_items(call, &update["content"], true);
    }
}

fn content_items(call: &mut ToolCall, list: &Value, _whole: bool) {
    for item in list.as_array().into_iter().flatten() {
        match item["type"].as_str() {
            Some("diff") => {
                let patch = item["patch"]["text"].as_str().map(str::to_owned);
                for change in item["changes"].as_array().into_iter().flatten() {
                    call.changes.push(FileChange {
                        path: change["path"].as_str().unwrap_or_default().to_owned(),
                        operation: change["operation"].as_str().unwrap_or("modify").to_owned(),
                        old: None,
                        new: None,
                        patch: patch.clone(),
                    });
                }
            }
            Some("terminal") => call.terminal = item["terminalId"].as_str().map(str::to_owned),
            Some("content") => {
                let text = block_text(&item["content"]);
                if !text.is_empty() {
                    if !call.output.is_empty() {
                        call.output.push('\n');
                    }
                    call.output.push_str(&text);
                }
            }
            _ => {}
        }
    }
}

/// `session/request_permission`. The title and subject are new in v2; the subject is a tool
/// call or a command. Files are the agent's own, so only the whole edit is answered.
pub fn permission(state: &mut State, rpc_id: Value, params: &Value) {
    let subject = &params["subject"];
    let mut tool_kind = "other".to_owned();
    let mut detail = params["description"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let mut files = Vec::new();
    match subject["type"].as_str() {
        Some("tool_call") => {
            let tool = &subject["toolCall"];
            let id = tool["toolCallId"].as_str().unwrap_or_default();
            if !id.is_empty() {
                patch_tool(state.tool(id), tool);
            }
            if let Some(call) = state.entries.iter().find_map(|e| match e {
                Entry::Tool(t) if t.id == id => Some(t),
                _ => None,
            }) {
                tool_kind.clone_from(&call.kind);
                files = call
                    .changes
                    .iter()
                    .map(|c| FileAsk {
                        path: c.path.clone(),
                        old: String::new(),
                        new: c.patch.clone().unwrap_or_default(),
                        hunks: Vec::new(),
                        decided: Vec::new(),
                    })
                    .collect();
            }
        }
        Some("command") => {
            "execute".clone_into(&mut tool_kind);
            let command = subject["command"].as_str().unwrap_or_default();
            let cwd = subject["cwd"].as_str().unwrap_or_default();
            detail = format!("{command}\nin {cwd}");
        }
        _ => {}
    }
    let ask = Ask {
        id: state.new_ask_id(),
        rpc_id,
        kind: AskKind::Permission {
            options: options_of(&params["options"]),
            tool_kind,
        },
        title: params["title"]
            .as_str()
            .unwrap_or("The agent asks permission")
            .to_owned(),
        detail,
        files,
        whole_only: true,
    };
    state.asks.push(ask);
    state.touch();
}

/// An MCP server as v2 spells it.
pub fn mcp_server(name: &str, command: &str, args: &[String], env: &[(String, String)]) -> Value {
    json!({
        "type": "stdio", "name": name, "command": command, "args": args,
        "env": env.iter().map(|(n, v)| json!({"name": n, "value": v})).collect::<Vec<_>>(),
    })
}
