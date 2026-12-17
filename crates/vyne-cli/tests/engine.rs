//! A fake agent over real processes (M37): it speaks MCP to `vyne mcp`, which starts the
//! engine (`vyne engine --background`) because none runs, and claims a card with no Vyne
//! window anywhere. The tray's numbers are the engine's `Status`, asked for here as the
//! tray asks. Nothing is faked but the agent, and the tray's drawing, which a test cannot see.
#![cfg(feature = "board")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_ipc::Client;
use serde_json::{Value, json};

const VYNE: &str = env!("CARGO_BIN_EXE_vyne");

/// An engine takes this long to start with nothing of the user's to load.
const STARTING: Duration = Duration::from_secs(120);

/// A directory of the test's own. The engine it starts is stopped when this goes.
struct Place {
    directory: PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        // Short, since socket paths of about 100 bytes are refused.
        let directory = std::env::temp_dir().join(format!("vm37-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        // The server refuses a socket directory that others can enter.
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        Self { directory }
    }

    fn socket(&self) -> PathBuf {
        self.directory.join("s.sock")
    }

    fn vyne(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(VYNE);
        command
            .args(arguments)
            .env("VYNE_NO_INIT", "1")
            .env("VYNE_NO_TRAY", "1")
            .env("VYNE_ENGINE_WAIT", "300")
            .env("VYNE_STATE_DIR", self.directory.join("state"))
            .env("VYNE_DATA_DIR", self.directory.join("data"))
            .env("VYNE_CONFIG_DIR", self.directory.join("config"))
            .env("HOME", &self.directory)
            .env_remove("XDG_RUNTIME_DIR")
            .stderr(Stdio::null());
        command
    }

    fn engine(&self) -> Client {
        let socket = board_ipc::socket_beside(&self.socket());
        let deadline = Instant::now() + STARTING;
        loop {
            match Client::connect(&socket) {
                Ok(client) => return client,
                Err(error) => assert!(Instant::now() < deadline, "no engine: {error}"),
            }
            sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let socket = self.socket();
        let _ = self
            .vyne(&["stop", "--force", "--socket", socket.to_str().unwrap()])
            .stdout(Stdio::null())
            .status();
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// An agent: a process that speaks MCP over its standard input and output.
struct Agent {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Agent {
    fn start(place: &Place, project: &str) -> Self {
        let socket = place.socket();
        let mut child = place
            .vyne(&[
                "mcp",
                "--socket",
                socket.to_str().unwrap(),
                "--project",
                project,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            next: 0,
        }
    }

    fn send(&mut self, message: &Value) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{message}").unwrap();
        input.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line).unwrap() > 0,
            "the relay closed"
        );
        let said: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(said["id"], id, "{said}");
        said
    }

    /// A tool call that must not be refused: what it returned.
    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let said = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        let result = &said["result"];
        assert_eq!(result["isError"], false, "{name}: {said}");
        result["structuredContent"].clone()
    }

    fn leave(mut self) {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn an_agent_through_vyne_mcp_claims_a_card_with_no_window_and_the_tray_counts_it() {
    let place = Place::new("claim");
    let project = place.directory.join("work");
    fs::create_dir_all(&project).unwrap();
    // A card is of a goal, whose worktree is made in the project's repository (M58).
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "first",
        ],
    ] {
        let made = std::process::Command::new("git")
            .arg("-C")
            .arg(&project)
            .args(args)
            .status()
            .unwrap();
        assert!(made.success());
    }
    // As the relay is told which project, and Vyne's known projects say what it is.
    let project = fs::canonicalize(&project).unwrap();
    let project = project.to_str().unwrap().to_owned();
    // Vyne's known projects, as `(known-projects)` keeps them: one root to a line.
    fs::create_dir_all(place.directory.join("state")).unwrap();
    fs::write(
        place.directory.join("state/projects"),
        format!("{project}\n"),
    )
    .unwrap();

    // No engine runs. The first call that needs one starts it.
    let mut agent = Agent::start(&place, &project);
    let hello = agent.request(
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "fake-agent", "version": "0"}}),
    );
    assert_eq!(hello["result"]["protocolVersion"], "2025-11-25");
    agent.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    let listed = agent.request("tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"claim") && names.contains(&"ask_user"),
        "{names:?}"
    );

    // Not a tool an agent may call, whatever the engine would do with it.
    let refused = agent.request(
        "tools/call",
        json!({"name": "board.add_card", "arguments": {}}),
    );
    assert_eq!(refused["error"]["code"], -32602);

    // sync_start is the first call that reaches the engine, and so starts it.
    let started = agent.tool("sync_start", json!({}));
    assert!(started["session_id"].as_i64().is_some(), "{started}");
    assert_eq!(started["project"], project.as_str());
    let mut engine = place.engine();

    // The user's side makes a card for the fake agent: no window involved.
    let made = engine
        .call(
            "board.add_card",
            json!({"deliverable": "g", "project": project, "title": "Write it",
                   "assignee": "fake-agent"}),
        )
        .unwrap();
    let card = made["card"]["id"].as_i64().unwrap();

    let work = agent.tool("next_work", json!({}));
    assert_eq!(work["cards"][0]["id"], card, "{work}");
    let claimed = agent.tool("claim", json!({"card_id": card, "files": ["src/lib.rs"]}));
    assert_eq!(claimed["card"]["status"], "claimed");

    // What the tray shows: one session, nothing waiting.
    let status = engine.status().unwrap();
    assert_eq!((status.sessions, status.needs_you), (1, 0));

    agent.tool(
        "report_step",
        json!({"card_id": card, "title": "Edited", "kind": "edit"}),
    );
    agent.tool("ask_user", json!({"card_id": card, "question": "Which?"}));
    assert_eq!(engine.status().unwrap().needs_you, 1);
    engine
        .call(
            "board.answer",
            json!({"card_id": card, "answer": "This one"}),
        )
        .unwrap();
    let work = agent.tool("next_work", json!({}));
    assert_eq!(work["answers"][0]["answer"], "This one", "{work}");
    agent.tool("complete_card", json!({"card_id": card, "summary": "done"}));
    let detail = engine.call("board.card", json!({"card_id": card})).unwrap();
    assert_eq!(detail["card"]["status"], "completed");
    assert_eq!(detail["steps"].as_array().unwrap().len(), 2);

    // The agent goes: its session ends at once, and the tray counts none.
    agent.leave();
    let deadline = Instant::now() + Duration::from_secs(10);
    while engine.status().unwrap().sessions != 0 {
        assert!(Instant::now() < deadline, "the session did not end");
        sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_modern_agent_gets_its_version_checked_and_a_plain_refusal_for_a_card_it_does_not_hold() {
    let place = Place::new("modern");
    let mut agent = Agent::start(&place, "/nowhere");
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "modern-agent", "version": "0"},
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let found = agent.request("server/discover", json!({"_meta": meta}));
    assert_eq!(found["result"]["supportedVersions"], json!(["2026-07-28"]));
    let old = agent.request(
        "tools/list",
        json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "1900-01-01"}}),
    );
    assert_eq!(old["error"]["code"], -32022);

    // Before sync_start nothing is claimed, and no engine has been started for it.
    let said = agent.request(
        "tools/call",
        json!({"_meta": meta, "name": "claim", "arguments": {"card_id": 1}}),
    );
    assert_eq!(said["result"]["isError"], true);
    assert!(
        said["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("sync_start")
    );
    assert!(!board_ipc::socket_beside(&place.socket()).exists());
}
