use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Starts a program with its input and output piped here.
///
/// One at a time: macOS cannot make a pipe that is closed to other programs from the
/// start, so one started meanwhile by another test could be given it, pass it on to
/// a server and keep it open for as long as that runs.
fn spawn(command: &mut Command) -> Child {
    static STARTING: Mutex<()> = Mutex::new(());
    // No test may be changed by the user's own init file.
    if command
        .get_envs()
        .all(|(name, _)| name != "VYNE_CONFIG_DIR")
    {
        let config = format!("vyne-c-{}-config", std::process::id());
        command.env("VYNE_CONFIG_DIR", std::env::temp_dir().join(config));
    }
    // No test may keep its recovery copies among the user's own.
    if command.get_envs().all(|(name, _)| name != "VYNE_STATE_DIR") {
        let state = format!("vyne-c-{}-state", std::process::id());
        command.env("VYNE_STATE_DIR", std::env::temp_dir().join(state));
    }
    // These test a server that quits with its last client, which is not the default.
    command.env("VYNE_NO_KEEP", "1");
    // Nor load the user's packages.
    if command.get_envs().all(|(name, _)| name != "VYNE_DATA_DIR") {
        let data = format!("vyne-c-{}-data", std::process::id());
        command.env("VYNE_DATA_DIR", std::env::temp_dir().join(data));
    }
    let _one = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run the vyne binary")
}

fn vyne(args: &[&str]) -> std::process::Output {
    spawn(Command::new(env!("CARGO_BIN_EXE_vyne")).args(args))
        .wait_with_output()
        .unwrap()
}

#[test]
fn version_flag_prints_the_version() {
    let output = vyne(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("vyne {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_arguments_fail_with_usage() {
    let output = vyne(&["--nope"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("usage:"));
}

/// Generous, so that a slow machine does not fail a test.
const PATIENCE: Duration = Duration::from_secs(30);

/// The lines of a program's output as they come, so that waiting for one can end.
fn lines(output: impl Read + Send + 'static) -> Receiver<String> {
    let (send, lines) = mpsc::channel();
    thread::spawn(move || {
        let mut output = BufReader::new(output);
        let mut line = String::new();
        while output.read_line(&mut line).is_ok_and(|read| read > 0) {
            if send.send(std::mem::take(&mut line)).is_err() {
                break;
            }
        }
    });
    lines
}

/// A directory of a test's own. The server in it is stopped before it goes.
struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> Self {
        let name = format!("vyne-c-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }

    /// One whose server stays when its clients have left, as most tests need.
    fn kept(name: &str) -> Self {
        let d = Self::new(name);
        fs::create_dir(d.0.join("config")).unwrap();
        let init = "(set-setting! \"keep-server-running\" #t)\n";
        fs::write(d.0.join("config/init.scm"), init).unwrap();
        d
    }

    fn socket(&self) -> String {
        self.0.join("run/s.sock").to_str().unwrap().to_owned()
    }

    /// Starts `vyne attach` in this directory.
    fn follow(&self, args: &[&str]) -> Child {
        spawn(
            Command::new(env!("CARGO_BIN_EXE_vyne"))
                .args(["attach", "--socket", "run/s.sock"])
                .args(args)
                .current_dir(&self.0)
                // A server it starts takes these from it.
                .env("VYNE_STATE_DIR", self.0.join("state"))
                .env("VYNE_CONFIG_DIR", self.0.join("config")),
        )
    }

    /// Runs `vyne attach` with `input`, and returns what it prints.
    #[track_caller]
    fn attach(&self, args: &[&str], input: &str) -> String {
        let mut child = self.follow(args);
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    #[track_caller]
    fn stop(&self, force: bool) -> Output {
        let socket = self.socket();
        let mut args = vec!["stop", "--socket", &socket];
        args.extend(force.then_some("--force"));
        vyne(&args)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        // Whatever the test came to, no server outlives it.
        self.stop(true);
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_search_is_printed_with_where_it_found() {
    let d = Directory::kept("search");
    fs::write(d.0.join("notes"), "one two\nTwo\n").unwrap();
    let shown = d.attach(
        &["notes"],
        "key C-s\ntext two\nshow\nkey C-s\nshow\nkey RET\nshow\n",
    );
    assert!(
        shown.contains("I-search: two  [1/2]\nmatches at 1:4-1:7* 2:0-2:3\n"),
        "{shown}"
    );
    assert!(
        shown.contains("I-search: two  [2/2]\nmatches at 1:4-1:7 2:0-2:3*\n"),
        "{shown}"
    );
    // Accepted, nothing is searched for and the cursor stays.
    let last = shown.rsplit_once("notes  line ").unwrap().1;
    assert!(
        last.starts_with("2 of 3, column 3  (Fundamental)\n"),
        "{shown}"
    );
    assert!(!last.contains("I-search"), "{shown}");
}

#[test]
fn attach_starts_a_server_that_keeps_the_session_until_stopped() {
    let d = Directory::kept("session");
    fs::write(d.0.join("notes"), "world\n").unwrap();
    let first = d.attach(&["notes"], "text hello \nkey C-z\nshow\n");
    assert!(first.starts_with("session 1\n"), "{first}");
    assert!(
        first.contains("notes (modified)  line 1 of 2, column 6  (Fundamental)\n| hello world\n"),
        "{first}"
    );
    // The message area, below the window.
    assert!(first.contains("| \nC-z is undefined\n"), "{first}");
    assert!(
        first.ends_with("detached; attach again with --session 1\n"),
        "{first}"
    );
    // The server it started goes on, with the session as it was left.
    assert!(UnixStream::connect(d.socket()).is_ok());
    // No second server takes its place.
    let second = vyne(&["server", "--socket", &d.socket()]);
    assert_eq!(second.status.code(), Some(3), "{second:?}");
    assert!(String::from_utf8_lossy(&second.stderr).contains("already listening"));
    let refused = d.stop(false);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(
        why.contains("unsaved changes in notes") && why.contains("--force"),
        "{why}"
    );
    assert_eq!(fs::read_to_string(d.0.join("notes")).unwrap(), "world\n");

    let mut child = d.follow(&["--session", "1"]);
    let mut stdin = child.stdin.take().unwrap();
    let news = lines(child.stdout.take().unwrap());
    stdin.write_all(b"show\nkey C-x C-s\n").unwrap();
    // News arrives without more input.
    let mut again = String::new();
    while !again.contains("message: Wrote ") {
        let line = news.recv_timeout(PATIENCE);
        again.push_str(&line.unwrap_or_else(|error| panic!("{error}: {again}")));
    }
    assert!(again.contains("| hello world\n"), "{again}");
    stdin.write_all(b"nonsense\nend\n").unwrap();
    // The session over, it exits without waiting for the end of the input.
    loop {
        match news.recv_timeout(PATIENCE) {
            Ok(line) => again.push_str(&line),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(error) => panic!("{error}: {again}"),
        }
    }
    assert!(child.wait().unwrap().success());
    drop(stdin);
    assert!(again.contains("error: not understood: nonsense"), "{again}");
    assert!(again.ends_with("session ended\n"), "{again}");
    assert_eq!(
        fs::read_to_string(d.0.join("notes")).unwrap(),
        "hello world\n"
    );

    let stopped = d.stop(false);
    assert!(stopped.status.success(), "{stopped:?}");
    // Its socket goes as it exits.
    let gone = Instant::now();
    while Path::new(&d.socket()).exists() {
        assert!(gone.elapsed() < Duration::from_secs(30));
        thread::sleep(Duration::from_millis(10));
    }
    let none = d.stop(false);
    assert_eq!(none.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&none.stderr).contains("no server at"));
}

#[test]
fn prompts_are_printed_once_their_candidates_are_read() {
    let d = Directory::kept("prompt");
    fs::write(d.0.join("notes"), "world\n").unwrap();
    fs::write(d.0.join("other"), "there\n").unwrap();
    // A name that would give the terminal orders.
    fs::write(d.0.join("z\u{1b}[2J"), "").unwrap();
    let said = d.attach(
        &["notes"],
        "key C-x C-f\nshow\ntext oth\nshow\nkey RET\nshow\n\
         key C-x b\nshow\nkey C-g\nkey M-x\ntext undo-r\nshow\nkey C-g\nopen z\u{1b}[2J\nshow\n",
    );
    assert!(said.contains("z\u{fffd}[2J  line 1"), "{said}");
    assert!(!said.contains('\u{1b}'), "{said:?}");
    let directory = d.0.display();
    // A directory in a file prompt has nothing selected: RET would open it.
    let asked = format!("Find file: {directory}/  [0/");
    assert!(said.contains(&asked), "{said}");
    // Beside a file, its size and how long ago it was changed.
    let narrowed = format!("Find file: {directory}/oth  [1/1]\n> other  -- 6 B, just now\n");
    assert!(said.contains(&narrowed), "{said}");
    assert!(said.contains("| there\n"), "{said}");
    // A buffer of a file is shown beside the file.
    assert!(
        said.contains("Switch to buffer:   [1/4]\n> *scratch*\n  *messages*\n  notes  -- /"),
        "{said}"
    );
    assert!(said.contains("/notes\n  other  -- /"), "{said}");
    assert!(
        said.contains(
            "M-x undo-r  [1/1]\n> undo-redo (C-M-_)  -- editing: Redo the change you last undid"
        ),
        "{said}"
    );
}

#[test]
fn a_line_is_gone_to_and_a_buffer_written_to_another_file() {
    let d = Directory::kept("goto");
    fs::write(d.0.join("notes"), "alpha\nbeta\ngamma\n").unwrap();
    // A prompt for text has no candidates to count.
    let input = "key M-g g\ntext 3\nshow\nkey RET\nshow\n\
         key C-x C-w\ntext copy\nshow\nkey M-RET\n";
    let printed = d.attach(&["notes"], input);
    assert!(printed.contains("Goto line: 3  [0/0]"), "{printed}");
    assert!(printed.contains("line 3 of 4, column 0"), "{printed}");
    let asked = format!("Write file: {}/copy  [", d.0.display());
    assert!(printed.contains(&asked), "{printed}");
    // The file is written after the client is answered, and the buffer takes its
    // name once the server has heard that it was.
    let since = Instant::now();
    loop {
        let after = d.attach(&["--session", "1"], "show\n");
        if after.contains("copy  line 3 of 4") {
            break;
        }
        assert!(since.elapsed() < PATIENCE, "{after}");
        thread::sleep(Duration::from_millis(50));
    }
    let written = fs::read_to_string(d.0.join("copy")).unwrap();
    assert_eq!(written, "alpha\nbeta\ngamma\n");
}

#[test]
fn text_is_killed_and_yanked_through_the_client() {
    let d = Directory::kept("kill");
    fs::write(d.0.join("notes"), "alpha beta\ngamma\ndelta\n").unwrap();
    // The first line goes with its break, and comes back at the end.
    let input = "key C-k C-k\nshow\nkey M-> C-y\nshow\n";
    let printed = d.attach(&["notes"], input);
    assert!(
        printed.contains("line 1 of 3, column 0  (Fundamental)\n| gamma\n| delta\n"),
        "{printed}"
    );
    assert!(
        printed.contains("| gamma\n| delta\n| alpha beta\n"),
        "{printed}"
    );
    // A word picked out with the mark moves to where the cursor goes next.
    let input = "key M-< C-SPC M-f C-w\nkey M-f C-y\nresize 3\nkey C-v\nshow\nend\n";
    let printed = d.attach(&["--session", "1"], input);
    // Scrolled a line down, with the word after "delta".
    assert!(
        printed.contains("line 2 of 4, column 10  (Fundamental)\n| deltagamma\n| alpha beta\n| \n"),
        "{printed}"
    );
}

#[test]
fn clients_that_start_at_once_share_one_server() {
    let d = Directory::kept("race");
    let mut sessions: Vec<String> = thread::scope(|scope| {
        let clients: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| d.attach(&[], "end\n")))
            .collect();
        clients
            .into_iter()
            .map(|client| client.join().unwrap().lines().next().unwrap().to_owned())
            .collect()
    });
    sessions.sort();
    assert_eq!(
        sessions,
        ["session 1", "session 2", "session 3", "session 4"]
    );
}

#[test]
fn a_server_that_cannot_start_is_reported() {
    let d = Directory::kept("cannot");
    // Something other than a directory is where the socket's directory goes.
    fs::write(d.0.join("run"), "").unwrap();
    let output = vyne(&["attach", "--socket", &d.socket()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(why.contains("cannot connect"), "{why}");

    // A server that is started and exits at once is not waited for.
    let socket = d.0.join("no/such/s.sock");
    let started = Instant::now();
    let output = vyne(&["attach", "--socket", socket.to_str().unwrap()]);
    assert!(started.elapsed() < PATIENCE / 2);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(why.contains("no server answered"), "{why}");
}

#[test]
fn unsaved_text_survives_a_server_that_is_killed() {
    let d = Directory::kept("crash");
    fs::write(d.0.join("notes"), "world\n").unwrap();
    let start = || {
        let child = spawn(
            Command::new(env!("CARGO_BIN_EXE_vyne"))
                .args(["server", "--socket", &d.socket()])
                .env("VYNE_STATE_DIR", d.0.join("state"))
                .env("VYNE_CONFIG_DIR", d.0.join("config")),
        );
        let since = Instant::now();
        while UnixStream::connect(d.socket()).is_err() {
            assert!(since.elapsed() < PATIENCE, "the server does not listen");
            thread::sleep(Duration::from_millis(20));
        }
        child
    };
    let mut server = start();
    d.attach(&["notes"], "text hello \n");
    // The copy, once it holds what was typed.
    let kept = || {
        let copies = fs::read_dir(d.0.join("state/recovery")).ok()?;
        copies
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                // Not one still being written, which a name starting with a dot is.
                let hidden = path.file_name()?.to_str()?.starts_with('.');
                (!hidden).then(|| fs::read_to_string(path).ok())?
            })
            .find(|text| text == "hello world\n")
    };
    let since = Instant::now();
    while kept().is_none() {
        assert!(since.elapsed() < PATIENCE, "no copy was kept");
        thread::sleep(Duration::from_millis(50));
    }
    // SIGKILL: the server has no chance to do anything more.
    server.kill().unwrap();
    server.wait().unwrap();
    assert_eq!(fs::read_to_string(d.0.join("notes")).unwrap(), "world\n");

    let mut server = start();
    let found = d.attach(&["notes"], "show\n");
    assert!(found.contains("| world\n"), "{found}");
    assert!(
        found.contains("notes has unsaved changes from an earlier run"),
        "{found}"
    );
    let saved = d.attach(
        &["notes"],
        "run recover-this-file\nshow\nkey C-x C-s\nshow\n",
    );
    assert!(saved.contains("| hello world\n"), "{saved}");
    // The file is written after the client is answered. Saved, no copy is left.
    let since = Instant::now();
    while fs::read_to_string(d.0.join("notes")).unwrap() != "hello world\n"
        || fs::read_dir(d.0.join("state/recovery")).unwrap().count() > 0
    {
        assert!(since.elapsed() < PATIENCE, "not saved, or a copy is left");
        thread::sleep(Duration::from_millis(50));
    }
    assert!(d.stop(false).status.success());
    assert!(server.wait().unwrap().success());
}

/// Waits for a server's socket to go.
#[track_caller]
fn gone(d: &Directory) {
    let since = Instant::now();
    while Path::new(&d.socket()).exists() {
        assert!(since.elapsed() < PATIENCE, "the server stays");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_server_quits_with_its_last_client_and_keeps_what_was_unsaved() {
    let d = Directory::new("quits");
    fs::write(d.0.join("notes"), "world\n").unwrap();
    let first = d.attach(&["notes"], "text hello \n");
    assert!(first.ends_with("the server is stopping\n"), "{first}");
    gone(&d);
    // At once, though the last may still be on its way out.
    let second = d.attach(&["notes"], "key C-x M-r\nshow\nkey C-x C-c\n");
    assert!(second.starts_with("session 1\n"), "{second}");
    assert!(
        second.contains("notes has unsaved changes from an earlier run"),
        "{second}"
    );
    assert!(second.contains("| hello world\n"), "{second}");
    gone(&d);
    assert_eq!(fs::read_to_string(d.0.join("notes")).unwrap(), "world\n");
}

#[test]
fn a_server_stays_while_another_client_does() {
    let d = Directory::new("two");
    let mut child = d.follow(&[]);
    let mut stdin = child.stdin.take().unwrap();
    let news = lines(child.stdout.take().unwrap());
    stdin.write_all(b"show\n").unwrap();
    let first = news.recv_timeout(PATIENCE).unwrap();
    assert_eq!(first, "session 1\n");
    let other = d.attach(&[], "show\n");
    assert!(
        other.ends_with("detached; attach again with --session 2\n"),
        "{other}"
    );
    // A connection that has not greeted it yet, open while the last client leaves,
    // only puts off its stopping.
    let probe = UnixStream::connect(d.socket()).unwrap();
    // Stopping it by name is not a client leaving.
    drop(stdin);
    assert!(child.wait().unwrap().success());
    thread::sleep(Duration::from_millis(200));
    drop(probe);
    gone(&d);
}
