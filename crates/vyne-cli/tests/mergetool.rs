//! `vyne mergetool` end to end, in a temporary repository: Git's own `git mergetool` runs
//! the built binary, which asks a real server to open the merge editor, and a client
//! standing for the window keys the answer in. Nothing of the user's is read or changed:
//! the repository, the home directory and Git's configuration are the test's own, and
//! Git is told its tool on its command line, not in any configuration file.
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
        let directory = PathBuf::from("/private/tmp").join(format!("vmt-{}-{name}", std::process::id()));
        let directory = if directory.parent().is_some_and(Path::is_dir) { directory } else { std::env::temp_dir().join(format!("vmt-{}-{name}", std::process::id())) };
        let _ = fs::remove_dir_all(&directory);
        fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
        Self { directory }
    }

    fn socket(&self) -> PathBuf {
        self.directory.join("s.sock")
    }

    fn repository(&self) -> PathBuf {
        self.directory.join("repo")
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

    /// Git in the test's repository, with nothing of the user's configuration.
    fn git(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(self.repository())
            .args(arguments)
            .env("GIT_CEILING_DIRECTORIES", "/private/tmp")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env("HOME", &self.directory);
        command
    }

    fn run(&self, arguments: &[&str]) -> String {
        let done = self.git(arguments).output().unwrap();
        String::from_utf8_lossy(&done.stdout).into_owned()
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

/// A repository whose merge of `side` stopped with a conflict in a.txt.
fn conflicted(place: &Place) {
    fs::create_dir(place.repository()).unwrap();
    let git = |arguments: &[&str]| assert!(place.git(arguments).output().unwrap().status.success(), "git {arguments:?}");
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "commit.gpgsign", "false"]);
    let file = place.repository().join("a.txt");
    fs::write(&file, "top\none\nend\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    git(&["switch", "-q", "-c", "side"]);
    fs::write(&file, "top\nSIDE\nend\n").unwrap();
    git(&["commit", "-q", "-a", "-m", "side"]);
    git(&["switch", "-q", "main"]);
    fs::write(&file, "top\nMAIN\nend\n").unwrap();
    git(&["commit", "-q", "-a", "-m", "main"]);
    assert!(!place.git(&["merge", "side"]).output().unwrap().status.success(), "the merge conflicts");
}

fn lines_of(client: &mut Client, wanted: &str, patience: Duration) -> bool {
    let deadline = Instant::now() + patience;
    while Instant::now() < deadline {
        if let Ok(ServerMessage::View(view)) = client.receive(Duration::from_millis(200))
            && format!("{view:?}").contains(wanted)
        {
            return true;
        }
    }
    false
}

fn keyed(client: &mut Client, keys: &[&str]) {
    for key in keys {
        client.send(Request::Key { key: (*key).to_owned() }).unwrap();
        sleep(Duration::from_millis(150));
    }
}

fn started(place: &Place) -> (Killed, Client) {
    let socket = place.socket();
    let server = Killed(place.vyne(&["server", "--socket", socket.to_str().unwrap()]).spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(120);
    let stream = loop {
        if let Ok(stream) = vyne_server::connect(&socket) {
            break stream;
        }
        assert!(Instant::now() < deadline, "no server became ready");
        sleep(Duration::from_millis(50));
    };
    let client = Client::greet(stream, Attach::New, Capabilities { versions: [("surface".to_owned(), 1)].into(), ..Capabilities::default() }).unwrap();
    (server, client)
}

fn mergetool(place: &Place) -> Child {
    let socket = place.socket();
    let cmd = format!("{VYNE} mergetool --socket {} \"$BASE\" \"$LOCAL\" \"$REMOTE\" \"$MERGED\"", socket.display());
    place
        .git(&["-c", "merge.tool=vyne", "-c", &format!("mergetool.vyne.cmd={cmd}"), "-c", "mergetool.vyne.trustExitCode=true", "-c", "mergetool.keepBackup=false", "-c", "mergetool.prompt=false", "mergetool"])
        .env("VYNE_NO_INIT", "1")
        .env("VYNE_STATE_DIR", place.directory.join("state"))
        .env("VYNE_DATA_DIR", place.directory.join("data"))
        .env("VYNE_CONFIG_DIR", place.directory.join("config"))
        .stdin(Stdio::null())
        .stdout(fs::File::create(place.directory.join("tool.out")).unwrap())
        .stderr(fs::File::create(place.directory.join("tool.err")).unwrap())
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

#[test]
fn git_mergetool_runs_vyne_mergetool_and_a_choice_resolves_the_file_which_git_stages() {
    let place = Place::new("ok");
    conflicted(&place);
    let (_server, mut client) = started(&place);
    let mut tool = mergetool(&place);
    let opened = lines_of(&mut client, "<<<<<<<", Duration::from_secs(30));
    assert!(opened, "the merge editor opened on the conflict");
    keyed(&mut client, &["C-c", "m", "O", "C-c", "C-c"]);
    assert_eq!(finished(&mut tool), Some(0), "git mergetool took it as resolved");
    assert_eq!(fs::read_to_string(place.repository().join("a.txt")).unwrap(), "top\nMAIN\nend\n");
    assert!(place.run(&["ls-files", "-u"]).is_empty(), "git staged what was resolved");
}

#[test]
fn leaving_the_editor_leaves_the_file_unmerged() {
    let place = Place::new("left");
    conflicted(&place);
    let (_server, mut client) = started(&place);
    let mut tool = mergetool(&place);
    assert!(lines_of(&mut client, "<<<<<<<", Duration::from_secs(30)), "the merge editor opened on the conflict");
    keyed(&mut client, &["C-c", "C-k"]);
    assert_eq!(finished(&mut tool), Some(1));
    assert!(fs::read_to_string(place.repository().join("a.txt")).unwrap().contains("<<<<<<<"), "the file is as Git left it");
    assert!(place.run(&["ls-files", "-u"]).contains("a.txt"), "still unmerged");
}
