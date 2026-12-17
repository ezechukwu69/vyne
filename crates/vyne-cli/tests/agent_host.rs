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
                json!({"project": project, "stage": "build", "title": "Count"}),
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
    let script = "echo role=$VYNE_BOARD_ROLE; pwd; while :; do sleep 1; done";
    let start = json!({"project": path, "goal": "auth", "program": "/bin/sh",
                       "args": ["-c", script], "agent": "fake"});
    let started = engine.call("board.start_master", start.clone()).unwrap();
    let run = started["run"].as_i64().unwrap();
    let found = wait_for_state(&mut engine, run, "running");
    for key in ["agent_pid", "host_pid"] {
        place.leftovers.push(proc_of(&found, key));
    }
    assert_eq!(found["role"], "master", "{found}");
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
    let again = engine.call("board.start_master", start).unwrap_err();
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
    let goal = engine
        .call("board.goal", json!({"project": path, "goal": "auth"}))
        .unwrap();
    assert_eq!(goal["master"]["run"], restarted, "{goal}");
    assert_eq!(run_of(&mut engine, run)["state"], "lost");
    kill_hard(&mut server);
}
