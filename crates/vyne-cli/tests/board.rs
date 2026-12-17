//! Real `vyne` processes: the one lock per user, the hand-off to a window process, and
//! a lock left by a process that was killed (M33). Nothing is faked but the window
//! process, which a test cannot draw.
#![cfg(feature = "board")]

use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use vyne_protocol::{Attach, Capabilities, Client, Request, ServerMessage, WindowKind};

const VYNE: &str = env!("CARGO_BIN_EXE_vyne");

/// A server takes this long to start with nothing of the user's to load.
const STARTING: Duration = Duration::from_secs(120);
const WAIT: Duration = Duration::from_secs(10);

/// A directory of the test's own, with its server socket's name in it. Removed with it.
struct Place {
    directory: PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        // Short, since socket paths of about 100 bytes are refused.
        let directory = std::env::temp_dir().join(format!("vm33-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        // Private, as the server insists, and made here since on Linux the first run of
        // `vyne` writes launcher entries under HOME (this directory) before the server
        // looks, which would make it with the umask's mode.
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        Self { directory }
    }

    fn socket(&self) -> PathBuf {
        self.directory.join("s.sock")
    }

    fn board_socket(&self) -> PathBuf {
        board_ipc::socket_beside(&self.socket())
    }

    /// A `vyne` command that touches nothing of the user's.
    fn vyne(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(VYNE);
        command
            .args(arguments)
            .env("VYNE_NO_INIT", "1")
            .env("VYNE_STATE_DIR", self.directory.join("state"))
            .env("VYNE_DATA_DIR", self.directory.join("data"))
            .env("VYNE_CONFIG_DIR", self.directory.join("config"))
            .env("HOME", &self.directory)
            .env_remove("XDG_RUNTIME_DIR")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn server(&self, extra: &[&str]) -> Server {
        let socket = self.socket();
        let mut arguments = vec!["server", "--socket", socket.to_str().unwrap()];
        arguments.extend_from_slice(extra);
        Server(self.vyne(&arguments).spawn().unwrap())
    }

    /// Waits until a server answers on both sockets, and returns the engine's process.
    fn ready(&self) -> u32 {
        let deadline = Instant::now() + STARTING;
        loop {
            if vyne_server::connect(&self.socket()).is_ok()
                && let Ok(mut engine) = board_ipc::Client::connect(&self.board_socket())
            {
                return engine.status().unwrap().pid;
            }
            assert!(Instant::now() < deadline, "no server became ready");
            sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// A server process, killed if the test fails before it is stopped.
struct Server(Child);

impl Server {
    fn exits_within(&mut self, patience: Duration) -> Option<i32> {
        let deadline = Instant::now() + patience;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status.code();
            }
            if Instant::now() > deadline {
                return None;
            }
            sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

#[test]
fn a_second_server_is_not_started_and_the_first_engine_stays() {
    let place = Place::new("lock");
    let mut first = place.server(&[]);
    let engine = place.ready();
    assert_eq!(engine, first.0.id());

    let mut second = place.server(&[]);
    assert_eq!(
        second.exits_within(WAIT),
        Some(3),
        "the server's TAKEN code"
    );
    assert_eq!(place.ready(), first.0.id(), "still the first engine");

    let stopped = place
        .vyne(&["stop", "--socket", place.socket().to_str().unwrap()])
        .status()
        .unwrap();
    assert!(stopped.success());
    assert_eq!(first.exits_within(WAIT), Some(0));
    assert!(
        !exists(&place.board_socket()),
        "the engine's socket is removed"
    );
}

#[test]
fn vyne_board_asks_the_window_process_to_show_the_board() {
    let place = Place::new("hand");
    let server = place.server(&[]);
    place.ready();
    let socket = place.socket();
    // A window process, which a test cannot draw, so that no window is started.
    let declared = Capabilities {
        open_windows: true,
        ..Capabilities::default()
    };
    let stream = vyne_server::connect(&socket).unwrap();
    let mut windows = Client::greet(stream, Attach::New, declared).unwrap();
    let asked = place
        .vyne(&[
            "board",
            "--socket",
            socket.to_str().unwrap(),
            "--project",
            "p1",
        ])
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert!(
        asked.status.success(),
        "{}",
        String::from_utf8_lossy(&asked.stderr)
    );
    let deadline = Instant::now() + WAIT;
    loop {
        if let Ok(ServerMessage::OpenWindow { kind, .. }) = windows.receive(WAIT) {
            assert_eq!(
                kind,
                WindowKind::Board {
                    project: Some("p1".to_owned()),
                    goal: None
                }
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the window process was not asked"
        );
    }
    // Asking started no other engine.
    assert_eq!(place.ready(), server.0.id());
}

#[test]
fn a_lock_left_by_a_killed_server_is_recovered_by_the_next() {
    let place = Place::new("kill");
    let mut first = place.server(&[]);
    let before = place.ready();

    // No chance to clean up: both sockets stay where they were.
    first.0.kill().unwrap();
    first.0.wait().unwrap();
    assert!(exists(&place.socket()) && exists(&place.board_socket()));

    let second = place.server(&[]);
    let after = place.ready();
    assert_eq!(after, second.0.id());
    assert_ne!(after, before);
}

#[test]
fn the_server_stays_after_the_last_client_leaves_unless_told_not_to() {
    for (extra, stays) in [(&[][..], true), (&["--no-keep"][..], false)] {
        let place = Place::new(if stays { "keep" } else { "nokeep" });
        let mut server = place.server(extra);
        place.ready();
        let stream = vyne_server::connect(&place.socket()).unwrap();
        let mut client = Client::greet(stream, Attach::New, Capabilities::default()).unwrap();
        client.send(Request::End).unwrap();
        drop(client);
        let exited = server.exits_within(if stays { Duration::from_secs(2) } else { WAIT });
        assert_eq!(exited.is_none(), stays, "{extra:?}: {exited:?}");
    }
}

#[test]
fn the_board_subcommands_parse() {
    let place = Place::new("not-yet");
    // `hook` starts an engine and `integrations install` writes config, so only the
    // read-only `integrations status` is run here: it parses and exits 0.
    let said = place.vyne(&["integrations", "status"]).output().unwrap();
    assert_eq!(said.status.code(), Some(0));
    // What does not parse is a usage error.
    for arguments in [&["engine"][..], &["relay"], &["integrations"], &["hook"]] {
        let said = place.vyne(arguments).output().unwrap();
        assert_eq!(said.status.code(), Some(2), "{arguments:?}");
    }
}
