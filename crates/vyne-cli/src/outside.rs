//! `vyne call` and `vyne mcp --editor`: the editor's API for outside programs
//! (`docs/site/outside.md`). The token the user granted is read from `VYNE_TOKEN`, so
//! that it is not seen in the list of processes.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use vyne_protocol::{Attach, Call, Capabilities, Client, Outside, Request, ServerMessage};

const WHAT: &str = "one of: commands, buffers, read BUFFER, open PATH, \
edit BUFFER OLD NEW, undo, process LINE, run COMMAND [ANSWER...], eval CODE";

/// One connection to the server, which keeps the session its calls are made in.
struct Calls {
    client: Client,
    token: Option<String>,
    /// The name of the grant to use without a token, looked up at each call so that
    /// granting takes effect at once.
    agent: Option<String>,
}

impl Calls {
    fn connect(socket: &Path) -> Result<Self, String> {
        let stream = vyne_server::connect(socket)
            .map_err(|error| format!("no server at {}: {error}", socket.display()))?;
        let client = Client::greet(stream, Attach::Control, Capabilities::default())
            .map_err(|error| error.to_string())?;
        let token = std::env::var("VYNE_TOKEN").ok();
        Ok(Self {
            client,
            token: token.filter(|token| !token.is_empty()),
            agent: None,
        })
    }

    fn make(&mut self, call: Call) -> Result<String, String> {
        let token = self.token.clone().or_else(|| {
            let name = self.agent.as_deref()?;
            let grants = vyne_core::outside::grants();
            let found = grants.into_iter().find(|grant| grant.name == name);
            found.map(|grant| grant.token)
        });
        let sent = self.client.send(Request::Outside(Outside { token, call }));
        let sent = sent.map_err(|error| error.to_string())?;
        loop {
            let said = self.client.receive(Duration::from_secs(60));
            match said.map_err(|error| error.to_string())? {
                ServerMessage::Outside { seq, ok, text } if seq == sent => {
                    return if ok { Ok(text) } else { Err(text) };
                }
                ServerMessage::Error { text, .. } => return Err(text),
                ServerMessage::Closed { .. } => return Err("the server closed".to_owned()),
                _ => {}
            }
        }
    }
}

/// The call that words name: a verb and its arguments.
fn parsed(verb: &str, rest: &[String]) -> Result<Call, String> {
    let call = match (verb, rest) {
        ("commands", []) => Call::Commands,
        ("buffers", []) => Call::Buffers,
        ("undo", []) => Call::Undo,
        ("read", [buffer]) => Call::Read {
            buffer: buffer.clone(),
        },
        ("open", [path]) => Call::Open {
            path: std::path::absolute(path)
                .map_err(|error| format!("bad path: {error}"))?
                .to_string_lossy()
                .into_owned(),
        },
        ("edit", [buffer, old, new]) => Call::Edit {
            buffer: buffer.clone(),
            old: old.clone(),
            new: new.clone(),
        },
        ("process", [line]) => Call::Process { line: line.clone() },
        ("run", [name, answers @ ..]) => Call::Command {
            name: name.clone(),
            answers: answers.to_vec(),
        },
        ("eval", [code]) => Call::Eval { code: code.clone() },
        _ => return Err(format!("vyne call takes {WHAT}")),
    };
    Ok(call)
}

pub fn call(socket: &Path, words: &[String]) -> Result<String, String> {
    let (verb, rest) = words.split_first().ok_or(WHAT)?;
    let call = parsed(verb, rest)?;
    Calls::connect(socket)?.make(call)
}

const INSTRUCTIONS: &str = "These tools work in the user's running Vyne editor. Reading \
needs no permission; the rest needs a token the user grants in the editor \
(grant-outside-access) and gives you as VYNE_TOKEN. Edits are not saved: the user \
reviews and saves them. undo takes all your edits back.";

/// The tools, one for each call.
fn tools() -> Vec<Value> {
    let tool = |name: &str, about: &str, arguments: &[&str]| {
        let properties = arguments
            .iter()
            .map(|argument| ((*argument).to_owned(), json!({ "type": "string" })));
        json!({
            "name": name,
            "description": about,
            "inputSchema": {
                "type": "object",
                "properties": properties.collect::<serde_json::Map<_, _>>(),
                "required": arguments,
            },
        })
    };
    vec![
        tool("commands", "List the editor's commands.", &[]),
        tool("buffers", "List the open buffers.", &[]),
        tool("read", "Read a buffer's text.", &["buffer"]),
        tool("open", "Open a file by its absolute path.", &["path"]),
        tool(
            "edit",
            "Replace the one place `old` is read in a buffer with `new`.",
            &["buffer", "old", "new"],
        ),
        tool("undo", "Undo all your edits.", &[]),
        tool("process", "Run a command line as a compilation.", &["line"]),
        tool("run", "Run an editor command.", &["name"]),
        tool("eval", "Evaluate Scheme in the editor.", &["code"]),
    ]
}

pub fn mcp(socket: &Path, agent: Option<String>) -> Result<(), String> {
    let mut calls = Calls::connect(socket)?;
    calls.agent = agent;
    let backend = move |tool: &str, args: Value| {
        let names: &[&str] = match tool {
            "read" => &["buffer"],
            "open" => &["path"],
            "edit" => &["buffer", "old", "new"],
            "process" => &["line"],
            "run" => &["name"],
            "eval" => &["code"],
            _ => &[],
        };
        let mut words = Vec::new();
        for name in names {
            let given = args.get(name).and_then(Value::as_str);
            words.push(
                given
                    .ok_or_else(|| format!("{tool} needs {name}"))?
                    .to_owned(),
            );
        }
        let text = calls.make(parsed(tool, &words)?)?;
        // Lists come as JSON already.
        Ok(match serde_json::from_str::<Value>(&text) {
            Ok(list @ Value::Array(_)) => json!({ "items": list }),
            _ => Value::String(text),
        })
    };
    let mut server = board_mcp::Server::with_tools(backend, tools(), INSTRUCTIONS);
    let mut out = io::stdout();
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|error| error.to_string())?;
        if let Some(reply) = server.handle_line(&line) {
            writeln!(out, "{reply}")
                .and_then(|()| out.flush())
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_a_call() {
        for tool in tools() {
            let name = tool["name"].as_str().unwrap();
            let required = tool["inputSchema"]["required"].as_array().unwrap();
            let words = vec!["x".to_owned(); required.len()];
            assert!(parsed(name, &words).is_ok(), "{name}");
        }
    }
}
