//! Agents that outlive Vyne (M51), over real processes. The engine in `vyne server` starts a
//! fake agent (a shell loop that counts) under `vyne agent-host`. The server is killed with
//! `kill -9`, the agent goes on counting, and a new server finds the run again with its output
//! still coming. Killing the host instead leaves nothing, and the run ends up lost.
#![cfg(feature = "board")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_host::Proc;
use board_ipc::Client;
use serde_json::{Value, json};

const VYNE: &str = env!("CARGO_BIN_EXE_vyne");
const STARTING: Duration = Duration::from_secs(120);
const PATIENCE: Duration = Duration::from_secs(30);

/// Prints `tick N` five times a second.
const COUNTER: &str = "i=0; while :; do echo tick $i; i=$((i+1)); sleep 0.2; done";

struct Place {
    directory: PathBuf,
    /// The process groups to kill when the test ends, pass or fail.
    leftovers: Vec<Proc>,
}

impl Place {
    fn new(name: &str) -> Self {
        // Short: the host's socket path, deep inside, must stay under about 100 bytes.
        let directory = std::env::temp_dir().join(format!("vm51-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            directory,
            leftovers: Vec::new(),
        }
    }

    fn socket(&self) -> PathBuf {
        self.directory.join("s.sock")
    }

    fn server(&self) -> Child {
        Command::new(VYNE)
            .args(["server", "--socket", self.socket().to_str().unwrap()])
            .env("VYNE_NO_INIT", "1")
            .env("VYNE_NO_TRAY", "1")
            .env("VYNE_STATE_DIR", self.directory.join("state"))
            .env("VYNE_DATA_DIR", self.directory.join("data"))
            .env("VYNE_CONFIG_DIR", self.directory.join("config"))
            .env("HOME", &self.directory)
            .env_remove("XDG_RUNTIME_DIR")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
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

    /// Starts the counter on a new node, and waits until its run is `running`.
    fn start_counter(&mut self, engine: &mut Client) -> Value {
        self.start(engine, COUNTER)
    }

    /// Starts `script` on a new node, and waits until its run is `running`.
    fn start(&mut self, engine: &mut Client, script: &str) -> Value {
        let project = fs::canonicalize(&self.directory).unwrap();
        let project = project.to_str().unwrap().to_owned();
        engine
            .call("board.add_project", json!({"path": project}))
            .unwrap();
        let made = engine
            .call(
                "board.add_card",
                json!({"deliverable": "g", "project": project, "title": "Count"}),
            )
            .unwrap();
        let node = made["card"]["id"].as_i64().unwrap();
        let started = engine
            .call(
                "board.run_start",
                json!({"node": node, "program": "/bin/sh", "args": ["-c", script],
                       "cwd": project, "agent": "counter"}),
            )
            .unwrap();
        let run = started["run"].as_i64().unwrap();
        let found = wait_for_state(engine, run, "running");
        for key in ["agent_pid", "host_pid"] {
            self.leftovers.push(proc_of(&found, key));
        }
        found
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        for proc in &self.leftovers {
            proc.kill_group();
        }
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn proc_of(run: &Value, key: &str) -> Proc {
    Proc {
        pid: u32::try_from(run[key].as_u64().unwrap()).unwrap(),
        started: None,
    }
}

/// The run `id` as `board.runs` gives it.
fn run_of(engine: &mut Client, id: i64) -> Value {
    let runs = engine.call("board.runs", json!({})).unwrap();
    runs["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|run| run["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("no run {id} in {runs}"))
}

fn wait_for_state(engine: &mut Client, id: i64, state: &str) -> Value {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let run = run_of(engine, id);
        if run["state"] == state {
            return run;
        }
        assert!(
            Instant::now() < deadline,
            "run {id} never became {state}: {run}"
        );
        sleep(Duration::from_millis(100));
    }
}

/// The highest count the agent has printed.
fn last_tick(engine: &mut Client, id: i64) -> u64 {
    let tail = engine
        .call("board.run_tail", json!({"run": id, "lines": 5}))
        .unwrap();
    tail["text"]
        .as_str()
        .unwrap()
        .lines()
        .filter_map(|line| line.trim().strip_prefix("tick ")?.parse().ok())
        .max()
        .unwrap_or_else(|| panic!("no ticks in {tail}"))
}

/// `kill -9`.
fn kill_hard(child: &mut Child) {
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn an_agent_outlives_a_killed_server_and_the_next_server_reattaches() {
    let mut place = Place::new("srv");
    let mut server = place.server();
    let mut engine = place.engine();
    let run = place.start_counter(&mut engine);
    let id = run["id"].as_i64().unwrap();
    let agent = proc_of(&run, "agent_pid");
    sleep(Duration::from_millis(600));
    let before = last_tick(&mut engine, id);

    drop(engine);
    kill_hard(&mut server);
    sleep(Duration::from_millis(600));
    assert!(agent.alive(), "the agent died with the server");

    let mut server = place.server();
    let mut engine = place.engine();
    let found = run_of(&mut engine, id);
    assert_eq!(found["state"], "running", "{found}");
    assert_eq!(found["agent_pid"], run["agent_pid"], "the same agent");
    let after = last_tick(&mut engine, id);
    assert!(
        after > before + 2,
        "the output went on: {before} then {after}"
    );

    kill_hard(&mut server);
}

#[test]
fn a_run_whose_host_is_killed_is_lost() {
    let mut place = Place::new("host");
    let mut server = place.server();
    let mut engine = place.engine();
    let run = place.start_counter(&mut engine);
    let id = run["id"].as_i64().unwrap();

    proc_of(&run, "host_pid").kill_group();
    let lost = wait_for_state(&mut engine, id, "lost");
    assert!(lost["ended_ms"].is_u64(), "{lost}");
    let agent = proc_of(&run, "agent_pid");
    let deadline = Instant::now() + PATIENCE;
    while agent.alive() {
        assert!(
            Instant::now() < deadline,
            "the orphaned agent was not killed"
        );
        sleep(Duration::from_millis(100));
    }

    kill_hard(&mut server);
}

/// The owner's stuck node (2026-12-18): a worker that sits idle with its run still running.
/// The user's retry stops it through its host, and the node is left ready, not waiting on it.
#[test]
fn retrying_a_node_stops_the_worker_still_on_it() {
    let mut place = Place::new("retry");
    let mut server = place.server();
    let mut engine = place.engine();
    let run = place.start_counter(&mut engine);
    let (id, node) = (run["id"].as_i64().unwrap(), run["node"].clone());
    let said = engine
        .call(
            "board.node_action",
            json!({"node": node, "action": "retry", "by": "user"}),
        )
        .unwrap();
    assert!(said["host"].is_null(), "its host answered: {said}");
    assert_eq!(said["node"]["node"], "open", "{said}");
    // The host stops the agent; the beat sees it end, and the node stays ready.
    let deadline = Instant::now() + PATIENCE;
    let ended = loop {
        engine.call("board.tick", json!({})).unwrap();
        let run = run_of(&mut engine, id);
        if !matches!(run["state"].as_str(), Some("starting" | "running")) {
            break run;
        }
        assert!(
            Instant::now() < deadline,
            "the worker was not stopped: {run}"
        );
        sleep(Duration::from_millis(100));
    };
    assert!(!proc_of(&ended, "agent_pid").alive(), "{ended}");
    let card = engine.call("board.card", json!({"card_id": node})).unwrap();
    assert_eq!(card["card"]["node"], "open", "{card}");
    kill_hard(&mut server);
}

#[test]
fn a_host_takes_typing_streams_output_and_its_agent_ends_in_exited() {
    let mut place = Place::new("io");
    let mut server = place.server();
    let mut engine = place.engine();
    let run = place.start(&mut engine, "while read l; do echo got $l; done");
    let id = run["id"].as_i64().unwrap();
    let dir = PathBuf::from(run["dir"].as_str().unwrap());

    let mut host = board_host::Client::connect(&dir).unwrap();
    host.input(b"hi\n").unwrap();
    let deadline = Instant::now() + PATIENCE;
    loop {
        let tail = engine
            .call("board.run_tail", json!({"run": id, "lines": 5}))
            .unwrap();
        if tail["text"].as_str().unwrap().contains("got hi") {
            break;
        }
        assert!(Instant::now() < deadline, "the typing was not read: {tail}");
        sleep(Duration::from_millis(100));
    }

    // A second client attaches, is sent what is held, and can still ask between outputs.
    let mut watcher = board_host::Client::connect(&dir).unwrap();
    watcher.attach().unwrap();
    let mut seen = Vec::new();
    while !String::from_utf8_lossy(&seen).contains("got hi") {
        match watcher.receive().unwrap() {
            board_host::Reply::Output { data } => seen.extend(board_host::decode(&data)),
            other => panic!("not output: {other:?}"),
        }
    }
    host.input(b"again\n").unwrap();
    assert!(watcher.status().unwrap().0, "asked while attached");

    host.signal("TERM").unwrap();
    let exited = wait_for_state(&mut engine, id, "exited");
    assert_eq!(exited["exit_signal"], 15, "{exited}");

    kill_hard(&mut server);
}

#[test]
fn a_goals_master_starts_in_a_checkout_of_its_branch_and_knows_its_role() {
    let mut place = Place::new("master");
    let mut server = place.server();
    let mut engine = place.engine();
    let project = fs::canonicalize(&place.directory).unwrap();
    let git = |args: &[&str]| {
        let done = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .current_dir(&project)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
    };
    git(&["init", "-q"]);
    fs::write(project.join("README"), "goal\n").unwrap();
    git(&["add", "README"]);
    git(&["commit", "-q", "-m", "first"]);
    let path = project.to_str().unwrap().to_owned();
    engine
        .call("board.add_project", json!({"path": path}))
        .unwrap();
    engine
        .call(
            "board.set_deliverable",
            json!({"project": path, "deliverable": {"title": "Auth", "slug": "auth"}}),
        )
        .unwrap();
    // By its name, it is given what Claude Code is.
    let claude = project.join("claude");
    let script = "echo role=$VYNE_BOARD_ROLE; pwd; while :; do sleep 1; done";
    fs::write(&claude, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let start = json!({"project": path, "goal": "auth", "program": claude,
                       "args": ["plan it"], "agent": "fake"});
    let remote = |engine: &mut Client, value: &str| {
        let setting = json!({"key": "remote_control", "value": value});
        engine.call("board.set_setting", setting).unwrap();
    };
    remote(&mut engine, "true");
    let started = engine.call("board.start_master", start.clone()).unwrap();
    let run = started["run"].as_i64().unwrap();
    let found = wait_for_state(&mut engine, run, "running");
    for key in ["agent_pid", "host_pid"] {
        place.leftovers.push(proc_of(&found, key));
    }
    assert_eq!(found["role"], "master", "{found}");
    // With Remote Control under the goal's name, as the setting says.
    let named = ["--remote-control", "auth", "plan it"].map(str::to_owned);
    let first = given_hooks(&place, &found);
    assert_eq!((&*first[0], &first[2..]), ("--session-id", &named[..]));
    // Off for new masters: this one keeps it when it starts again.
    remote(&mut engine, "false");
    let checkout = started["checkout"].as_str().unwrap().to_owned();
    assert!(
        checkout.ends_with(".vyne/worktrees/auth.master"),
        "{checkout}"
    );
    assert!(PathBuf::from(&checkout).join("README").is_file());
    // Its output says its role and where it runs.
    let deadline = Instant::now() + PATIENCE;
    loop {
        let tail = engine
            .call("board.run_tail", json!({"run": run, "lines": 5}))
            .unwrap();
        let text = tail["text"].as_str().unwrap_or_default().to_owned();
        if text.contains("role=master") && text.contains(".vyne/worktrees/auth.master") {
            break;
        }
        assert!(Instant::now() < deadline, "no role in {text:?}");
        sleep(Duration::from_millis(100));
    }
    let goal = engine
        .call("board.goal", json!({"project": path, "goal": "auth"}))
        .unwrap();
    assert_eq!(goal["master"]["run"], run, "{goal}");
    assert_eq!(goal["status"], "planning", "{goal}");
    // One master a goal.
    let again = engine
        .call("board.start_master", start.clone())
        .unwrap_err();
    assert!(again.to_string().contains("has a master"), "{again}");

    // Lost (its host and agent killed), it is started again on the engine's beat, in the same
    // checkout, from where it had read to.
    proc_of(&found, "host_pid").kill_group();
    proc_of(&found, "agent_pid").kill_group();
    let deadline = Instant::now() + PATIENCE;
    let restarted = loop {
        let beat = engine.call("board.tick", json!({})).unwrap();
        if let Some(id) = beat["restarted"][0].as_i64() {
            break id;
        }
        assert!(
            Instant::now() < deadline,
            "the lost master was never started again"
        );
        sleep(Duration::from_millis(200));
    };
    let again = wait_for_state(&mut engine, restarted, "running");
    for key in ["agent_pid", "host_pid"] {
        place.leftovers.push(proc_of(&again, key));
    }
    assert_eq!(again["role"], "master");
    // The fake wrote no conversation to go on with, so it has a session of its own.
    let next = given_hooks(&place, &again);
    assert_eq!((&*next[0], &next[2..]), ("--session-id", &named[..]));
    assert_ne!(next[1], first[1]);
    let goal = engine
        .call("board.goal", json!({"project": path, "goal": "auth"}))
        .unwrap();
    assert_eq!(goal["master"]["run"], restarted, "{goal}");
    assert_eq!(run_of(&mut engine, run)["state"], "lost");
    // So does a new master in its place (R), once; and a goal's first one now has none.
    let replaced = engine
        .call(
            "board.replace_master",
            json!({"project": path, "goal": "auth"}),
        )
        .unwrap();
    let fresh = wait_for_state(&mut engine, replaced["run"].as_i64().unwrap(), "running");
    engine
        .call(
            "board.set_deliverable",
            json!({"project": path, "deliverable": {"title": "Docs", "slug": "docs"}}),
        )
        .unwrap();
    let mut other = start;
    other["goal"] = json!("docs");
    let other = engine.call("board.start_master", other).unwrap();
    let other = wait_for_state(&mut engine, other["run"].as_i64().unwrap(), "running");
    for run in [&fresh, &other] {
        for key in ["agent_pid", "host_pid"] {
            place.leftovers.push(proc_of(run, key));
        }
    }
    assert_eq!(given_hooks(&place, &fresh)[2..], named);
    assert_eq!(given_hooks(&place, &other)[2..], named[2..]);
    kill_hard(&mut server);
}

/// As Claude Code does with `--session-id` and `--resume`: it writes its conversation to a file
/// named by its session, and sends no hook.
const HOOKLESS: &str = r#"#!/bin/sh
case "$1" in --session-id|--resume) ;; *) echo "no session: $*"; exit 1 ;; esac
d="$HOME/.claude/projects/any-name"; mkdir -p "$d"
[ "$1" = --session-id ] && [ -f "$d/$2.jsonl" ] && exit 1
printf '{"type":"assistant","sessionId":"%s","cwd":"%s","message":{"content":[{"type":"text","text":"said after %s"}]}}\n' "$2" "$(pwd)" "$1" >> "$d/$2.jsonl"
while :; do sleep 1; done
"#;

/// The board works without Vyne's hooks in the agent's settings, and so does the chat.
#[test]
fn the_chat_has_the_words_of_a_master_that_sends_no_hook() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut place = Place::new("hookless");
    let mut server = place.server();
    let mut engine = place.engine();
    let project = fs::canonicalize(&place.directory).unwrap();
    for args in [
        &["init", "-q"][..],
        &["commit", "-q", "--allow-empty", "-m", "first"],
    ] {
        let done = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(&project)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
    }
    let claude = project.join("claude");
    fs::write(&claude, HOOKLESS).unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let path = project.to_str().unwrap().to_owned();
    engine
        .call("board.add_project", json!({"path": path}))
        .unwrap();
    engine
        .call(
            "board.set_deliverable",
            json!({"project": path, "deliverable": {"title": "Auth", "slug": "auth"}}),
        )
        .unwrap();
    let run = engine
        .call(
            "board.start_master",
            json!({"project": path, "goal": "auth", "program": claude,
                   "args": ["plan"], "agent": "claude-code"}),
        )
        .unwrap()["run"]
        .as_i64()
        .unwrap();
    let first = wait_for_state(&mut engine, run, "running");
    for key in ["agent_pid", "host_pid"] {
        place.leftovers.push(proc_of(&first, key));
    }
    let chat_with = |engine: &mut Client, words: &str| {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let chat = engine
                .call("board.goal_chat", json!({"project": path, "goal": "auth"}))
                .unwrap();
            if chat["entries"].to_string().contains(words) {
                return chat;
            }
            assert!(Instant::now() < deadline, "no {words:?} in {chat}");
            sleep(Duration::from_millis(100));
        }
    };
    let chat = chat_with(&mut engine, "said after --session-id");

    // Lost and started again, it goes on with the same session, and the chat with it.
    proc_of(&first, "host_pid").kill_group();
    proc_of(&first, "agent_pid").kill_group();
    let deadline = Instant::now() + PATIENCE;
    let next = loop {
        let beat = engine.call("board.tick", json!({})).unwrap();
        if let Some(id) = beat["restarted"][0].as_i64() {
            break id;
        }
        assert!(Instant::now() < deadline, "never started again");
        sleep(Duration::from_millis(200));
    };
    let again = wait_for_state(&mut engine, next, "running");
    for key in ["agent_pid", "host_pid"] {
        place.leftovers.push(proc_of(&again, key));
    }
    let after = chat_with(&mut engine, "said after --resume");
    assert_eq!(after["session"], chat["session"]);
    kill_hard(&mut server);
}

/// Says its version, else writes the password it was given and its arguments, and waits. The
/// test is the server it would open.
const OPENCODE: &str = r#"#!/bin/sh
[ "$1" = --version ] && { echo 1.19.6; exit; }
printf '%s\n' "$OPENCODE_SERVER_PASSWORD" "$OPENCODE_CONFIG_CONTENT" "$@" > "$HOME/told.tmp"
mv "$HOME/told.tmp" "$HOME/told"
while :; do sleep 1; done
"#;

/// Answers as OpenCode's server does: nothing waits, and `events` come down the stream.
fn opencode_server(port: u16, password: &str, events: std::sync::mpsc::Receiver<Value>) {
    use base64::Engine as _;
    use std::io::{BufRead as _, BufReader, Write as _};
    let key = base64::engine::general_purpose::STANDARD.encode(format!("opencode:{password}"));
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let mut events = Some(events);
    for mut stream in listener.incoming().flatten() {
        let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
        let first = lines.next().unwrap().unwrap();
        let heads: Vec<String> = lines
            .map_while(|line| line.ok().filter(|line| !line.is_empty()))
            .collect();
        if !heads.contains(&format!("Authorization: Basic {key}")) {
            let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\n\r\n");
            continue;
        }
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
        if first.starts_with("GET /event ") {
            let Some(events) = events.take() else {
                continue;
            };
            std::thread::spawn(move || {
                for event in events {
                    let _ = write!(stream, "data: {event}\n\n");
                }
            });
        } else {
            let empty = if first.contains("/session") {
                "{}"
            } else {
                "[]"
            };
            let _ = stream.write_all(empty.as_bytes());
        }
    }
}

/// OpenCode runs no hook: its host asks its server, and tells the board of it.
#[test]
fn an_opencode_runs_state_comes_from_its_server_and_its_password_is_written_nowhere() {
    let mut place = Place::new("opencode");
    let mut server = place.server();
    let mut engine = place.engine();
    let project = fs::canonicalize(&place.directory).unwrap();
    let program = project.join("opencode");
    fs::write(&program, OPENCODE).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let path = project.to_str().unwrap().to_owned();
    engine
        .call("board.add_project", json!({"path": path}))
        .unwrap();
    let made = engine
        .call(
            "board.add_card",
            json!({"deliverable": "g", "project": path, "title": "Count"}),
        )
        .unwrap();
    let run = engine
        .call(
            "board.run_start",
            json!({"node": made["card"]["id"], "program": program, "args": ["--prompt", "go"],
                   "cwd": path, "agent": "opencode"}),
        )
        .unwrap()["run"]
        .as_i64()
        .unwrap();
    let found = wait_for_state(&mut engine, run, "running");
    for key in ["agent_pid", "host_pid"] {
        place.leftovers.push(proc_of(&found, key));
    }
    let deadline = Instant::now() + PATIENCE;
    let told = loop {
        if let Ok(told) = fs::read_to_string(project.join("told")) {
            break told;
        }
        assert!(Instant::now() < deadline, "it never started");
        sleep(Duration::from_millis(50));
    };
    let told: Vec<&str> = told.lines().collect();
    let password = told[0].to_owned();
    assert_eq!(password.len(), 32);
    assert_eq!(
        (told[2], told[4], told[5]),
        ("--port", "--hostname", "127.0.0.1")
    );
    assert_eq!(told[6..], ["--prompt", "go"]);
    let port = told[3].parse().unwrap();
    let (events, coming) = std::sync::mpsc::channel();
    let theirs = password.clone();
    std::thread::spawn(move || opencode_server(port, &theirs, coming));

    let mut live_is = |live: &str| {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let found = run_of(&mut engine, run);
            if found["live"] == live {
                return;
            }
            assert!(Instant::now() < deadline, "never {live}: {found}");
            sleep(Duration::from_millis(100));
        }
    };
    let event = |kind: &str, properties: Value| {
        events
            .send(json!({"type": kind, "properties": properties}))
            .unwrap();
    };
    let status = |kind: &str| json!({"sessionID": "ses_1", "status": {"type": kind}});
    event("session.status", status("busy"));
    live_is("working");
    event(
        "permission.asked",
        json!({"id": "per_1", "sessionID": "ses_1"}),
    );
    live_is("waiting_for_permission");
    event(
        "permission.replied",
        json!({"sessionID": "ses_1", "requestID": "per_1"}),
    );
    live_is("working");
    event("session.status", status("idle"));
    live_is("quiet");

    // The password is in no file of the run or the board, and no argument.
    let kept = Command::new("grep")
        .args(["-rl", &password])
        .args([project.join("state"), project.join("data")])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&kept.stdout), "");
    let asked = Command::new("ps")
        .args(["-o", "args=", "-p", &found["agent_pid"].to_string()])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&asked.stdout).contains(&password));
    kill_hard(&mut server);
}

/// Checks that `run` was started with the hooks and tools of this build and of `place`'s
/// engine, once, and that its hooks find that engine; the rest of its arguments.
fn given_hooks(place: &Place, run: &Value) -> Vec<String> {
    let dir = PathBuf::from(run["dir"].as_str().unwrap());
    let started: board_host::Run = board_host::read_json(&dir.join(board_host::RUN)).unwrap();
    let socket = place.socket().to_str().unwrap().to_owned();
    assert_eq!(started.env["VYNE_SOCKET"], socket);
    let at = started.args.len() - 4;
    let (rest, given) = started.args.split_at(at);
    assert_eq!((&*given[0], &*given[2]), ("--settings", "--mcp-config"));
    let hooks: Value = serde_json::from_str(&given[1]).unwrap();
    for event in [
        "SessionStart",
        "UserPromptSubmit",
        "PostToolUse",
        "Stop",
        "SessionEnd",
    ] {
        let want = format!("{VYNE} hook {event} --injected --socket {socket}");
        assert_eq!(hooks["hooks"][event][0]["hooks"][0]["command"], want);
    }
    let tools: Value = serde_json::from_str(&given[3]).unwrap();
    assert_eq!(tools["mcpServers"]["vyne-board"]["command"], VYNE);
    rest.to_vec()
}

/// A fake worker (M54): commits a file in its node's worktree (`shared.txt` for the nodes
/// titled left and right, which so overlap and conflict), says so, and waits for the test to
/// let it exit. Run again on a node it committed to, it is the fixer: it brings the goal's
/// branch in, keeping its own side.
const WORKER: &str = r#"n=$(printf '%s' "$*" | sed -n 's/.*node #\([0-9]*\).*/\1/p')
id="-c user.name=w -c user.email=w@w"
if git log --format=%s | grep -qx "node $n"; then
  git $id merge -q -X ours -m "resolve $n" task/auth && echo "resolved $n"
else
  case "$*" in *'"left"'*|*'"right"'*) f=shared.txt ;; *) f=node$n.txt ;; esac
  echo "$n" > "$f"; git add -A; git $id commit -qm "node $n" && echo "committed $n"
fi
while [ ! -f "$HOME/stop-$VYNE_BOARD_RUN" ] && [ ! -f "$HOME/stop-all" ]; do sleep 0.2; done"#;

#[test]
fn workers_run_side_by_side_pass_results_down_and_the_goals_branch_holds_them_all() {
    let mut place = Place::new("swarm");
    let mut server = place.server();
    let mut engine = place.engine();
    let project = fs::canonicalize(&place.directory).unwrap();
    let git = |args: &[&str]| {
        let done = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&project)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
        String::from_utf8(done.stdout).unwrap()
    };
    git(&["init", "-q"]);
    fs::write(project.join("README"), "goal\n").unwrap();
    git(&["add", "README"]);
    git(&["commit", "-q", "-m", "first"]);
    // By its name, it is given what Claude Code is.
    let worker = project.join("claude");
    fs::write(&worker, format!("#!/bin/sh\n{WORKER}\n")).unwrap();
    fs::set_permissions(&worker, fs::Permissions::from_mode(0o755)).unwrap();
    git(&["add", "claude"]);
    git(&["commit", "-q", "-m", "worker"]);
    let path = project.to_str().unwrap().to_owned();
    let call = |engine: &mut Client, tool: &str, args: Value| {
        engine
            .call(tool, args.clone())
            .unwrap_or_else(|error| panic!("{tool} {args}: {error}"))
    };
    call(&mut engine, "board.add_project", json!({"path": path}));
    call(
        &mut engine,
        "board.set_deliverable",
        json!({"project": path, "deliverable": {"title": "Auth", "slug": "auth"}}),
    );
    for (key, value) in [
        ("agent_program:fake", worker.to_str().unwrap()),
        ("who_accepts", "master"),
        // Nothing here may start a real agent.
        ("agent_program:claude-code", "/usr/bin/false"),
        ("agent_program:codex", "/usr/bin/false"),
    ] {
        call(
            &mut engine,
            "board.set_setting",
            json!({"key": key, "value": value}),
        );
    }

    // The master, a loop that waits; the test speaks for it.
    let start = json!({"project": path, "goal": "auth", "program": "/bin/sh",
                       "args": ["-c", "while :; do sleep 1; done"], "agent": "fake"});
    let master_run = call(&mut engine, "board.start_master", start)["run"]
        .as_i64()
        .unwrap();
    let found = wait_for_state(&mut engine, master_run, "running");
    for key in ["agent_pid", "host_pid"] {
        place.leftovers.push(proc_of(&found, key));
    }
    let master = call(
        &mut engine,
        "sync_start",
        json!({"agent": "fake", "cwd": path, "project": path, "run": master_run}),
    )["session_id"]
        .clone();
    let items = json!([
        {"title": "base", "agent": "fake"},
        {"title": "left", "agent": "fake", "after": [0], "files": ["shared.txt"]},
        {"title": "right", "agent": "fake", "after": [0], "files": ["shared.txt"]},
        {"title": "join", "agent": "fake", "after": [1, 2]},
    ]);
    call(
        &mut engine,
        "submit_plan",
        json!({"session_id": master, "title": "Auth", "items": items}),
    );
    let goal = call(
        &mut engine,
        "board.goal",
        json!({"project": path, "goal": "auth"}),
    );
    let plan = goal["nodes"][0]["id"].clone();
    let made: Vec<i64> = call(
        &mut engine,
        "board.node_action",
        json!({"node": plan, "action": "accept", "by": "user"}),
    )["made"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    let [base, left, right, join] = made[..] else {
        panic!("{made:?}")
    };

    // Each beat starts the ready nodes' workers; the test binds each to its run, as `vyne mcp`
    // would, and waits for its commit.
    // The server's own beat may be the one that starts them: new worker runs are looked for.
    let mut known: Vec<i64> = Vec::new();
    let mut beat = |engine: &mut Client, want: usize| -> Vec<i64> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            engine.call("board.tick", json!({})).unwrap();
            let runs = engine.call("board.runs", json!({})).unwrap();
            let started: Vec<i64> = runs["runs"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|run| run["role"] == "worker")
                .filter_map(|run| run["id"].as_i64())
                .filter(|id| !known.contains(id))
                .collect();
            if started.len() >= want {
                assert_eq!(started.len(), want, "{runs}");
                known.extend(&started);
                return started;
            }
            assert!(
                Instant::now() < deadline,
                "only {started:?} started: {runs}"
            );
            sleep(Duration::from_millis(100));
        }
    };
    let bind = |engine: &mut Client, place: &mut Place, run: i64, said: &str| -> (Value, i64) {
        let found = wait_for_state(engine, run, "running");
        for key in ["agent_pid", "host_pid"] {
            place.leftovers.push(proc_of(&found, key));
        }
        let prompt = given_hooks(place, &found);
        assert!(prompt.len() == 1 && prompt[0].starts_with("You are a worker on node #"));
        let session = engine
            .call(
                "sync_start",
                json!({"agent": "fake", "cwd": found["worktree"], "project": path, "run": run}),
            )
            .unwrap()["session_id"]
            .clone();
        let deadline = Instant::now() + PATIENCE;
        loop {
            let tail = engine
                .call("board.run_tail", json!({"run": run, "lines": 5}))
                .unwrap();
            if tail["text"].as_str().unwrap_or_default().contains(said) {
                break;
            }
            assert!(Instant::now() < deadline, "{run} never said {said}: {tail}");
            sleep(Duration::from_millis(100));
        }
        (session, found["node"].as_i64().unwrap())
    };
    // Completes the node for its worker, which then exits.
    let home = place.directory.clone();
    let finish = |engine: &mut Client, session: &Value, node: i64, handoff: &str| {
        let runs = engine.call("board.runs", json!({})).unwrap();
        let run = runs["runs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|run| run["node"] == node && run["state"] == "running")
            .unwrap_or_else(|| panic!("no worker on {node}: {runs}"))["id"]
            .clone();
        engine
            .call(
                "complete_card",
                json!({"session_id": session, "card_id": node, "summary": "done",
                       "handoff": handoff}),
            )
            .unwrap();
        fs::write(home.join(format!("stop-{run}")), "").unwrap();
    };
    let accept = |engine: &mut Client, node: i64| -> String {
        let said = engine
            .call(
                "accept_node",
                json!({"session_id": master, "node": node, "reason": "looks right"}),
            )
            .unwrap();
        said["node"]["node"].as_str().unwrap().to_owned()
    };

    let runs = beat(&mut engine, 1);
    let (session, node) = bind(&mut engine, &mut place, runs[0], "committed");
    assert_eq!(node, base);
    finish(&mut engine, &session, base, "base made node file");
    assert_eq!(accept(&mut engine, base), "done");

    // Left and right run at the same time, and change the same file.
    let runs = beat(&mut engine, 2);
    let mut sessions = Vec::new();
    for run in runs {
        sessions.push(bind(&mut engine, &mut place, run, "committed"));
    }
    // The master's feed, kept whole: reading it moves its cursor. (The server's own beat may
    // be the one that sees the overlap.)
    let mut feed = String::new();
    let deadline = Instant::now() + PATIENCE;
    while !feed.contains("\"running\"") {
        engine.call("board.tick", json!({})).unwrap();
        let read = engine
            .call("wait_events", json!({"session_id": master, "wait_secs": 0}))
            .unwrap();
        feed.push_str(&read.to_string());
        assert!(
            Instant::now() < deadline,
            "the running overlap was never seen: {feed}"
        );
        sleep(Duration::from_millis(200));
    }
    for (session, node) in &sessions {
        let handoff = if *node == left {
            "left wrote shared"
        } else {
            "right wrote shared"
        };
        finish(&mut engine, session, *node, handoff);
    }
    assert_eq!(accept(&mut engine, left), "done");
    // The second conflicts: blocked, and the goal's branch is left as it was.
    assert_eq!(accept(&mut engine, right), "blocked");
    feed.push_str(
        &call(
            &mut engine,
            "wait_events",
            json!({"session_id": master, "wait_secs": 0}),
        )
        .to_string(),
    );
    for kind in ["\"conflict\"", "\"overlap\"", "\"plan\"", "\"running\""] {
        assert!(feed.contains(kind), "no {kind} in {feed}");
    }
    // The master has it worked again: the fixer brings the goal in and keeps its side.
    call(
        &mut engine,
        "retry_node",
        json!({"session_id": master, "node": right, "note": "bring the goal in",
               "reason": "conflict in shared.txt"}),
    );
    let runs = beat(&mut engine, 1);
    let (session, node) = bind(&mut engine, &mut place, runs[0], "resolved");
    assert_eq!(node, right);
    finish(
        &mut engine,
        &session,
        right,
        "right wrote shared, merged with left",
    );
    assert_eq!(accept(&mut engine, right), "done");

    // Join gets what the nodes before it handed down.
    let runs = beat(&mut engine, 1);
    let (session, node) = bind(&mut engine, &mut place, runs[0], "committed");
    assert_eq!(node, join);
    let context = call(&mut engine, "get_context", json!({"session_id": session}));
    let needs = context["nodes"][0]["needs"].to_string();
    assert!(needs.contains("left wrote shared"), "{context}");
    assert!(needs.contains("merged with left"), "{context}");
    assert_eq!(context["nodes"][0]["goal"]["slug"], "auth", "{context}");
    finish(&mut engine, &session, join, "joined");
    assert_eq!(accept(&mut engine, join), "done");

    // The goal's branch holds every node's work.
    for file in [format!("node{base}.txt"), format!("node{join}.txt")] {
        git(&["cat-file", "-e", &format!("task/auth:{file}")]);
    }
    assert_eq!(
        git(&["show", "task/auth:shared.txt"]).trim(),
        right.to_string()
    );
    fs::write(project.join("stop-all"), "").unwrap();
    kill_hard(&mut server);
}

/// The last lines of a run show as its screen does (Peek, M55): what the agent erased and
/// moved over is gone, with no escapes left. Typed to, left, the server killed and started
/// again, the screen is still there to read.
#[test]
fn a_runs_screen_is_peeked_without_opening_it_across_a_restart() {
    let mut place = Place::new("peek");
    let mut server = place.server();
    let mut engine = place.engine();
    let script = r"printf 'draft line\r\033[2Kscreen top\n'; while read l; do printf '\033[1mgot\033[0m %s\n' $l; done";
    let run = place.start(&mut engine, script);
    let id = run["id"].as_i64().unwrap();
    let dir = PathBuf::from(run["dir"].as_str().unwrap());
    let peeked = |engine: &mut Client, want: &str| -> Value {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let tail = engine
                .call("board.run_tail", json!({"run": id, "lines": 3}))
                .unwrap();
            if tail["text"].as_str().unwrap_or_default().contains(want) {
                return tail;
            }
            assert!(Instant::now() < deadline, "never {want:?}: {tail}");
            sleep(Duration::from_millis(100));
        }
    };
    board_host::Client::connect(&dir)
        .unwrap()
        .input(b"one\n")
        .unwrap();
    let tail = peeked(&mut engine, "got one");
    assert_eq!(tail["screen"], true, "{tail}");
    let text = tail["text"].as_str().unwrap();
    assert!(text.starts_with("screen top"), "{text:?}");
    assert!(
        !text.contains("draft") && !text.contains('\u{1b}'),
        "{text:?}"
    );

    drop(engine);
    kill_hard(&mut server);
    let mut server = place.server();
    let mut engine = place.engine();
    board_host::Client::connect(&dir)
        .unwrap()
        .input(b"two\n")
        .unwrap();
    let tail = peeked(&mut engine, "got two");
    assert_eq!(tail["screen"], true, "{tail}");
    assert!(tail["text"].as_str().unwrap().contains("got one"), "{tail}");
    board_host::Client::connect(&dir)
        .unwrap()
        .signal("TERM")
        .unwrap();
    wait_for_state(&mut engine, id, "exited");
    kill_hard(&mut server);
}
