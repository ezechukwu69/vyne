//! `vyne askpass` end to end: a fake caller (what Git or ssh would run, here the built
//! binary run by the test) asks a real server, a client standing for the window types the
//! answer where it shows as dots, and the caller prints it. No real key, server or
//! repository is involved, and nothing of the user's is read or changed.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use vyne_protocol::{Attach, Capabilities, Client, Request, ServerMessage};

const VYNE: &str = env!("CARGO_BIN_EXE_vyne");

struct Place {
    directory: PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        let directory =
            PathBuf::from("/private/tmp").join(format!("vap-{}-{name}", std::process::id()));
        let directory = if directory.parent().is_some_and(Path::is_dir) {
            directory
        } else {
            std::env::temp_dir().join(format!("vap-{}-{name}", std::process::id()))
        };
        let _ = fs::remove_dir_all(&directory);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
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
            .env("VYNE_NO_KEEP", "1")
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
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn keyed(client: &mut Client, keys: &[&str]) {
    for key in keys {
        client
            .send(Request::Key {
                key: (*key).to_owned(),
            })
            .unwrap();
        sleep(Duration::from_millis(150));
    }
}

fn started(place: &Place) -> (Killed, Client) {
    let socket = place.socket();
    let server = Killed(
        place
            .vyne(&["server", "--socket", socket.to_str().unwrap()])
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(120);
    let stream = loop {
        if let Ok(stream) = vyne_server::connect(&socket) {
            break stream;
        }
        assert!(Instant::now() < deadline, "no server became ready");
        sleep(Duration::from_millis(50));
    };
    let client = Client::greet(
        stream,
        Attach::New,
        Capabilities {
            versions: [("surface".to_owned(), 1)].into(),
            ..Capabilities::default()
        },
    )
    .unwrap();
    (server, client)
}

/// What the fake caller of Git or ssh does: runs `vyne` with `VYNE_ASKPASS=1` and the
/// question as its only argument, as they do.
fn caller(place: &Place) -> Child {
    place
        .vyne(&["Password for 'https://me@example.test': "])
        .env("VYNE_ASKPASS", "1")
        .env("VYNE_SOCKET", place.socket())
        .stdout(fs::File::create(place.directory.join("caller.out")).unwrap())
        .stderr(fs::File::create(place.directory.join("caller.err")).unwrap())
        .spawn()
        .unwrap()
}

fn finished(child: &mut Child) -> Option<i32> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    None
}

/// Every file under the test's directory that holds `needle`.
fn holding(directory: &Path, needle: &str, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            holding(&path, needle, found);
        } else if kind.is_file()
            && fs::read(&path).is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
        {
            found.push(path);
        }
    }
}

/// Reads until the view of a window has `wanted`, keeping every view's text.
fn seen_until(client: &mut Client, wanted: &str, patience: Duration, all: &mut String) -> bool {
    let deadline = Instant::now() + patience;
    while Instant::now() < deadline {
        if let Ok(ServerMessage::View(view)) = client.receive(Duration::from_millis(200)) {
            let text = format!("{view:?}");
            all.push_str(&text);
            if text.contains(wanted) {
                return true;
            }
        }
    }
    false
}

const SECRET: &str = "hunter2zq";

#[test]
fn the_secret_typed_in_the_dots_prompt_reaches_the_caller_and_nowhere_else() {
    let place = Place::new("ok");
    let (_server, mut client) = started(&place);
    let mut tool = caller(&place);
    let mut all = String::new();
    assert!(
        seen_until(
            &mut client,
            "Password for",
            Duration::from_secs(30),
            &mut all
        ),
        "the question was shown"
    );
    for letter in SECRET.chars() {
        keyed(&mut client, &[&letter.to_string()]);
    }
    assert!(
        seen_until(
            &mut client,
            "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}",
            Duration::from_secs(10),
            &mut all
        ),
        "the input shows as dots"
    );
    keyed(&mut client, &["RET"]);
    assert_eq!(finished(&mut tool), Some(0), "the caller got an answer");
    assert_eq!(
        fs::read_to_string(place.directory.join("caller.out")).unwrap(),
        format!("{SECRET}\n"),
        "the secret is on the caller's standard output alone"
    );
    assert_eq!(
        fs::read_to_string(place.directory.join("caller.err")).unwrap(),
        ""
    );
    // Drain what the window was sent after the answer.
    let _ = seen_until(
        &mut client,
        "never appears",
        Duration::from_secs(1),
        &mut all,
    );
    assert!(
        !all.contains(SECRET),
        "no view of the window held the secret"
    );
    let mut found = Vec::new();
    holding(&place.directory, SECRET, &mut found);
    found.retain(|path| path.file_name().is_none_or(|name| name != "caller.out"));
    assert!(found.is_empty(), "the secret is in no file: {found:?}");
}

#[test]
fn cancelling_the_prompt_fails_the_caller_and_prints_nothing() {
    let place = Place::new("cancel");
    let (_server, mut client) = started(&place);
    let mut tool = caller(&place);
    let mut all = String::new();
    assert!(seen_until(
        &mut client,
        "Password for",
        Duration::from_secs(30),
        &mut all
    ));
    keyed(&mut client, &["a", "b", "C-g"]);
    assert_eq!(finished(&mut tool), Some(1), "the caller failed");
    assert_eq!(
        fs::read_to_string(place.directory.join("caller.out")).unwrap(),
        ""
    );
    assert!(
        fs::read_to_string(place.directory.join("caller.err"))
            .unwrap()
            .contains("cancelled")
    );
}

#[test]
fn with_no_server_the_caller_fails_at_once() {
    let place = Place::new("none");
    let mut tool = caller(&place);
    assert_eq!(finished(&mut tool), Some(1));
    assert_eq!(
        fs::read_to_string(place.directory.join("caller.out")).unwrap(),
        ""
    );
}
