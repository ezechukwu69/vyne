//! A remote host over a fake `ssh` (M47): the engine runs here, `board_exec` uploads this
//! very `vyne` build to the "remote" (a sandbox HOME on this machine), tunnels the engine's
//! socket there, and an agent that runs `vyne relay --remote` on it claims work. The
//! `ssh` is a script that runs the command locally: no real host is ever reached.
#![cfg(feature = "board")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_core::Remote;
use board_exec::{Builds, Executor, Session};
use board_ipc::Client;
use serde_json::{Value, json};

const VYNE: &str = env!("CARGO_BIN_EXE_vyne");

struct Place(PathBuf);

impl Place {
    fn new() -> Self {
        // Short: socket paths of about 100 bytes are refused.
        let dir = PathBuf::from(format!("/tmp/vm47-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }

    fn vyne(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(VYNE);
        command
            .args(arguments)
            .env("VYNE_NO_INIT", "1")
            .env("VYNE_NO_TRAY", "1")
            .env("VYNE_STATE_DIR", self.0.join("state"))
            .env("VYNE_DATA_DIR", self.0.join("data"))
            .env("VYNE_CONFIG_DIR", self.0.join("config"))
            .env("HOME", &self.0)
            .env_remove("XDG_RUNTIME_DIR")
            .stderr(Stdio::null());
        command
    }

    fn socket(&self) -> PathBuf {
        self.0.join("s.sock")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let socket = self.socket();
        let _ = self
            .vyne(&["stop", "--force", "--socket", socket.to_str().unwrap()])
            .stdout(Stdio::null())
            .status();
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Lets the run's program end, however the test does: its host outlives the engine.
struct Stop(PathBuf);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = fs::write(&self.0, "");
    }
}

fn ask(input: &mut impl Write, output: &mut impl BufRead, message: &Value) -> Value {
    writeln!(input, "{message}").unwrap();
    input.flush().unwrap();
    let mut line = String::new();
    assert!(output.read_line(&mut line).unwrap() > 0, "the relay closed");
    serde_json::from_str(&line).unwrap()
}

#[test]
fn an_agent_on_a_fake_remote_reaches_the_desktop_engine_through_the_tunnel() {
    let place = Place::new();
    let project = place.0.join("work");
    fs::create_dir_all(&project).unwrap();
    let project = fs::canonicalize(&project).unwrap();
    let project = project.to_str().unwrap().to_owned();
    fs::create_dir_all(place.0.join("state")).unwrap();
    fs::write(place.0.join("state/projects"), format!("{project}\n")).unwrap();

    // The desktop engine.
    let socket = place.socket();
    let mut engine_process = place
        .vyne(&[
            "engine",
            "--background",
            "--socket",
            socket.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let board = board_ipc::socket_beside(&socket);
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut engine = loop {
        match Client::connect(&board) {
            Ok(client) => break client,
            Err(error) => assert!(Instant::now() < deadline, "no engine: {error}"),
        }
        sleep(Duration::from_millis(50));
    };

    // The fake ssh, and this build as the one to upload.
    let ssh = place.0.join("ssh");
    fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../board-exec/tests/fake-ssh"),
        &ssh,
    )
    .unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    // On Linux a child another test forks while the script is open for writing keeps it
    // open until that child runs its program, and running the script meanwhile fails
    // with "Text file busy"; board-exec's tests wait the same way.
    for _ in 0..100 {
        let tried = std::process::Command::new(&ssh)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match tried {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            _ => break,
        }
    }
    let remote = Remote {
        name: "box".into(),
        host: "localhost".into(),
        port: None,
        user: None,
        auth: board_core::Auth::Default,
        jump: None,
    };
    let triple = board_exec::detect(&Executor::Local)
        .unwrap()
        .triple()
        .unwrap();
    let builds = Builds {
        dir: place.0.join("none"),
        own: Some((triple.to_owned(), PathBuf::from(VYNE))),
    };
    let session =
        Session::open_with(Executor::with_program(remote, &ssh), &builds, &board).unwrap();
    assert!(session.installed.uploaded);

    // A worker's run, as the engine started it; its program only waits.
    engine
        .call("board.add_project", json!({"path": project}))
        .unwrap();
    let made = engine
        .call(
            "board.add_card",
            json!({"deliverable": "g", "project": project, "title": "Count"}),
        )
        .unwrap();
    let node = made["card"]["id"].clone();
    let stop = Stop(place.0.join("stop"));
    let wait = format!(
        "while [ -d '{}' ] && [ ! -e '{}' ]; do sleep 0.2; done",
        place.0.display(),
        stop.0.display()
    );
    let run = engine
        .call(
            "board.run_start",
            json!({"node": node, "program": "/bin/sh", "args": ["-c", wait],
                   "cwd": project, "agent": "claude-code", "role": "worker"}),
        )
        .unwrap()["run"]
        .as_i64()
        .unwrap();

    // What an agent on the remote runs; the fake's HOME is the sandbox beside the script.
    // As an agent started for a card is told: the desktop's project, its terminal's tab, its
    // run. That machine is not believed: this one calls itself a master, which its run is not.
    let command = format!("{} --project '{project}'", session.command);
    let mut agent = Command::new("sh")
        .args(["-c", &command])
        .env("VYNE_BOARD_TERMINAL", "*Claude Code @ box*")
        .env("VYNE_BOARD_RUN", run.to_string())
        .env("VYNE_BOARD_ROLE", "master")
        .env("HOME", place.0.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = agent.stdin.take().unwrap();
    let mut output = BufReader::new(agent.stdout.take().unwrap());
    let said = ask(
        &mut input,
        &mut output,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "remote-agent", "version": "0"}}}),
    );
    assert_eq!(said["result"]["protocolVersion"], "2025-11-25", "{said}");
    let started = ask(
        &mut input,
        &mut output,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "sync_start", "arguments": {}}}),
    );
    assert_eq!(started["result"]["isError"], false, "{started}");
    assert_eq!(engine.status().unwrap().sessions, 1);
    // Bound to its run, as `vyne mcp` binds one here: the node and the role are the engine's.
    let told: Value =
        serde_json::from_str(started["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        told["run"],
        json!({"id": run, "node": node, "role": "worker"})
    );
    let listed = ask(
        &mut input,
        &mut output,
        &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
    );
    assert!(listed.to_string().contains("\"submit_plan\""), "{listed}");
    let plan = ask(
        &mut input,
        &mut output,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {
            "name": "submit_plan", "arguments": {"items": []}}}),
    );
    assert_eq!(plan["result"]["isError"], true, "{plan}");
    let refused = plan["result"]["content"][0]["text"].as_str().unwrap();
    assert!(refused.contains("orchestrator's tool"), "{refused}");

    drop(input);
    assert!(agent.wait().unwrap().success());

    // A run that does not live is refused, not guessed at.
    let mut other = Command::new("sh")
        .args(["-c", &command])
        .env("VYNE_BOARD_RUN", (run + 99).to_string())
        .env("HOME", place.0.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = other.stdin.take().unwrap();
    let mut output = BufReader::new(other.stdout.take().unwrap());
    let refused = ask(
        &mut input,
        &mut output,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "sync_start", "arguments": {"agent": "claude-code"}}}),
    );
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert!(refused.to_string().contains("no live run"), "{refused}");
    drop(input);
    assert!(other.wait().unwrap().success());
    drop(stop);
    let deadline = Instant::now() + Duration::from_secs(10);
    while engine.status().unwrap().sessions != 0 {
        assert!(Instant::now() < deadline, "the session did not end");
        sleep(Duration::from_millis(50));
    }
    let _ = engine_process.kill();
    let _ = engine_process.wait();
}
