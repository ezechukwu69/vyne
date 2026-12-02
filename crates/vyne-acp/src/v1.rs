//! ACP version 1, as Vyne serves it. Checked against `schema/v1/schema.json` and the
//! initialization page on 2026-12-02 (see the crate's docs).
//!
//! The turn ends with the answer to `session/prompt`. Vyne serves `fs/*` and `terminal/*`.
//! Modes are `session/set_mode`. Signing in is `authenticate`. A session comes back with
//! `session/load`. A tool call begins with `tool_call`.

use serde_json::{Value, json};

use crate::model::{
    Ask, AskKind, Entry, FileAsk, FileChange, PermissionOption, PlanEntry, Role, State, ToolCall,
    ToolStatus, short,
};

/// The text of a content block, if it is text; others are named.
pub(crate) fn block_text(block: &Value) -> String {
    match block["type"].as_str() {
        Some("text") => block["text"].as_str().unwrap_or_default().to_owned(),
        Some("image") => "[image]".to_owned(),
        Some("audio") => "[audio]".to_owned(),
        Some("resource_link") => format!(
            "[{}]",
            block["name"]
                .as_str()
                .or(block["uri"].as_str())
                .unwrap_or("link")
        ),
        Some("resource") => format!(
            "[{}]",
            block["resource"]["uri"].as_str().unwrap_or("resource")
        ),
        _ => String::new(),
    }
}

pub fn new_session_params(cwd: &str, mcp: &[Value]) -> Value {
    json!({"cwd": cwd, "mcpServers": mcp})
}

pub fn load_params(session: &str, cwd: &str, mcp: &[Value]) -> Value {
    json!({"sessionId": session, "cwd": cwd, "mcpServers": mcp})
}

pub fn prompt_params(session: &str, blocks: Vec<Value>) -> Value {
    json!({"sessionId": session, "prompt": blocks})
}

/// Reads the answer to `session/new` or `session/load`.
pub fn read_session(state: &mut State, answer: &Value) {
    if let Some(id) = answer["sessionId"].as_str() {
        state.session_id = id.to_owned();
    }
    // Modes are v1's own, and shown as an option like the rest.
    if let Some(modes) = answer["modes"]["availableModes"].as_array() {
        let choices = modes
            .iter()
            .filter_map(|m| Some((m["id"].as_str()?.to_owned(), m["name"].as_str()?.to_owned())))
            .collect();
        state.config.retain(|option| option.id != "mode");
        state.config.push(crate::model::ConfigOption {
            id: "mode".to_owned(),
            name: "Mode".to_owned(),
            current: answer["modes"]["currentModeId"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            choices,
            category: "mode".to_owned(),
        });
    }
    config_options(state, &answer["configOptions"]);
    state.touch();
}

pub(crate) fn config_options(state: &mut State, list: &Value) {
    let Some(list) = list.as_array() else { return };
    for option in list {
        let (Some(id), Some(name)) = (
            option["configId"].as_str().or(option["id"].as_str()),
            option["name"].as_str(),
        ) else {
            continue;
        };
        if option["type"].as_str().is_some_and(|kind| kind != "select") {
            continue;
        }
        let mut choices = Vec::new();
        let mut take = |item: &Value| {
            if let (Some(value), Some(name)) = (item["value"].as_str(), item["name"].as_str()) {
                choices.push((value.to_owned(), name.to_owned()));
            }
        };
        for item in option["options"].as_array().into_iter().flatten() {
            match item["options"].as_array() {
                Some(group) => group.iter().for_each(&mut take),
                None => take(item),
            }
        }
        state.config.retain(|have| have.id != id);
        state.config.push(crate::model::ConfigOption {
            id: id.to_owned(),
            name: name.to_owned(),
            current: option["currentValue"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            choices,
            category: option["category"].as_str().unwrap_or("other").to_owned(),
        });
    }
}

/// The reason a turn stopped, from the answer to `session/prompt`.
pub fn stop_reason(answer: &Value) -> String {
    answer["stopReason"]
        .as_str()
        .unwrap_or("end_turn")
        .to_owned()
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
        "tool_call" => {
            let call = state.tool(update["toolCallId"].as_str().unwrap_or_default());
            *call = ToolCall {
                id: call.id.clone(),
                ..ToolCall::default()
            };
            patch_tool(call, update, true);
        }
        "tool_call_update" => {
            let call = state.tool(update["toolCallId"].as_str().unwrap_or_default());
            patch_tool(call, update, false);
        }
        "plan" => {
            state.plan = update["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| PlanEntry {
                    content: e["content"].as_str().unwrap_or_default().to_owned(),
                    status: e["status"].as_str().unwrap_or("pending").to_owned(),
                })
                .collect();
            state.touch();
        }
        "current_mode_update" => {
            let mode = update["currentModeId"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if let Some(option) = state.config.iter_mut().find(|o| o.id == "mode") {
                option.current = mode;
            }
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
        // usage_update and what a later version adds: nothing to show yet.
        _ => {}
    }
}

/// Fields of a `tool_call` or `tool_call_update`, which differ only in that the first is whole.
fn patch_tool(call: &mut ToolCall, update: &Value, _whole: bool) {
    if let Some(title) = update["title"].as_str() {
        call.title = title.to_owned();
    }
    if let Some(kind) = update["kind"].as_str() {
        call.kind = kind.to_owned();
    }
    if let Some(status) = update["status"].as_str() {
        call.status = Some(ToolStatus::read(status));
    }
    if let Some(list) = update["locations"].as_array() {
        call.locations = list
            .iter()
            .filter_map(|l| {
                let path = l["path"].as_str()?;
                Some(match l["line"].as_u64() {
                    Some(line) => format!("{path}:{line}"),
                    None => path.to_owned(),
                })
            })
            .collect();
    }
    if !update["rawInput"].is_null() {
        call.input = short(&update["rawInput"].to_string(), 300);
    }
    // A content list replaces what was there.
    if let Some(list) = update["content"].as_array() {
        call.changes.clear();
        call.output.clear();
        for item in list {
            match item["type"].as_str() {
                Some("diff") => call.changes.push(FileChange {
                    path: item["path"].as_str().unwrap_or_default().to_owned(),
                    operation: if item["oldText"].is_null() {
                        "add"
                    } else {
                        "modify"
                    }
                    .to_owned(),
                    old: item["oldText"].as_str().map(str::to_owned),
                    new: item["newText"].as_str().map(str::to_owned),
                    patch: None,
                }),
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
}

/// `session/request_permission`: the tool call and the options to choose among.
pub fn permission(state: &mut State, rpc_id: Value, params: &Value) {
    let tool = &params["toolCall"];
    let id = tool["toolCallId"].as_str().unwrap_or_default();
    // The call may be new here: make it known so that the panel shows what is asked.
    if !id.is_empty() {
        let call = state.tool(id);
        patch_tool(call, tool, false);
    }
    let options = options_of(&params["options"]);
    let title = tool["title"]
        .as_str()
        .unwrap_or("The agent asks to do something")
        .to_owned();
    let kind = tool["kind"].as_str().unwrap_or("other").to_owned();
    let files = state
        .entries
        .iter()
        .find_map(|e| match e {
            Entry::Tool(t) if t.id == id => Some(&t.changes),
            _ => None,
        })
        .map(|changes| changes.iter().map(file_ask).collect())
        .unwrap_or_default();
    let detail = tool["rawInput"]["command"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_default();
    let ask = Ask {
        id: state.new_ask_id(),
        rpc_id,
        kind: AskKind::Permission {
            options,
            tool_kind: kind,
        },
        title,
        detail,
        files,
        whole_only: false,
    };
    state.asks.push(ask);
    state.touch();
}

pub(crate) fn file_ask(change: &FileChange) -> FileAsk {
    FileAsk::new(
        change.path.clone(),
        change.old.clone().unwrap_or_default(),
        change.new.clone().unwrap_or_default(),
    )
}

pub(crate) fn options_of(list: &Value) -> Vec<PermissionOption> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| {
            Some(PermissionOption {
                id: o["optionId"].as_str()?.to_owned(),
                name: o["name"].as_str().unwrap_or_default().to_owned(),
                kind: o["kind"].as_str().unwrap_or("allow_once").to_owned(),
            })
        })
        .collect()
}

/// An MCP server as v1 spells it.
pub fn mcp_server(name: &str, command: &str, args: &[String], env: &[(String, String)]) -> Value {
    json!({
        "name": name, "command": command, "args": args,
        "env": env.iter().map(|(n, v)| json!({"name": n, "value": v})).collect::<Vec<_>>(),
    })
}
