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
        let directory =
            PathBuf::from("/private/tmp").join(format!("vmt-{}-{name}", std::process::id()));
        let directory = if directory.parent().is_some_and(Path::is_dir) {
            directory
        } else {
            std::env::temp_dir().join(format!("vmt-{}-{name}", std::process::id()))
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
    let git = |arguments: &[&str]| {
        assert!(
            place.git(arguments).output().unwrap().status.success(),
            "git {arguments:?}"
        )
    };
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
    assert!(
        !place
            .git(&["merge", "side"])
            .output()
            .unwrap()
            .status
            .success(),
        "the merge conflicts"
    );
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

fn mergetool(place: &Place) -> Child {
    let socket = place.socket();
    let cmd = format!(
        "{VYNE} mergetool --socket {} \"$BASE\" \"$LOCAL\" \"$REMOTE\" \"$MERGED\"",
        socket.display()
    );
    place
        .git(&[
            "-c",
            "merge.tool=vyne",
            "-c",
            &format!("mergetool.vyne.cmd={cmd}"),
            "-c",
            "mergetool.vyne.trustExitCode=true",
            "-c",
            "mergetool.keepBackup=false",
            "-c",
            "mergetool.prompt=false",
            "mergetool",
        ])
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
    assert_eq!(
        finished(&mut tool),
        Some(0),
        "git mergetool took it as resolved"
    );
    assert_eq!(
        fs::read_to_string(place.repository().join("a.txt")).unwrap(),
        "top\nMAIN\nend\n"
    );
    assert!(
        place.run(&["ls-files", "-u"]).is_empty(),
        "git staged what was resolved"
    );
}

#[test]
fn leaving_the_editor_leaves_the_file_unmerged() {
    let place = Place::new("left");
    conflicted(&place);
    let (_server, mut client) = started(&place);
    let mut tool = mergetool(&place);
    assert!(
        lines_of(&mut client, "<<<<<<<", Duration::from_secs(30)),
        "the merge editor opened on the conflict"
    );
    keyed(&mut client, &["C-c", "C-k"]);
    assert_eq!(finished(&mut tool), Some(1));
    assert!(
        fs::read_to_string(place.repository().join("a.txt"))
            .unwrap()
            .contains("<<<<<<<"),
        "the file is as Git left it"
    );
    assert!(
        place.run(&["ls-files", "-u"]).contains("a.txt"),
        "still unmerged"
    );
}

// Jujutsu: `jj resolve --tool vyne` and `jj split -i --tool vyne`, with the tool given on jj's
// own command line (never in a configuration), against the built binary and a real server.

fn has_jj() -> bool {
    let found = Command::new("jj")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !found {
        eprintln!("jj is not installed: the test does nothing");
    }
    found
}

impl Place {
    fn jj_repository(&self) -> PathBuf {
        self.directory.join("jjrepo")
    }

    /// Jujutsu in the test's repository, with nothing of the user's configuration.
    fn jj(&self, arguments: &[&str]) -> Command {
        let config = self.directory.join("jj.toml");
        fs::write(
            &config,
            "[user]\nname = \"Test User\"\nemail = \"test@example.com\"\n",
        )
        .unwrap();
        let mut command = Command::new("jj");
        command
            .args(["--no-pager", "--color=never", "-R"])
            .arg(self.jj_repository())
            .args(arguments)
            .current_dir(&self.directory)
            .env("JJ_CONFIG", config)
            .env("JJ_EDITOR", "false")
            .env("HOME", &self.directory)
            .env("GIT_CEILING_DIRECTORIES", "/private/tmp");
        command
    }

    fn jj_run(&self, arguments: &[&str]) -> String {
        let done = self.jj(arguments).output().unwrap();
        assert!(
            done.status.success(),
            "jj {arguments:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8_lossy(&done.stdout).into_owned()
    }

    fn jj_init(&self) {
        fs::create_dir(self.jj_repository()).unwrap();
        let done = Command::new("jj")
            .args(["git", "init"])
            .arg(self.jj_repository())
            .env("JJ_CONFIG", self.directory.join("jj.toml"))
            .env("HOME", &self.directory)
            .env("GIT_CEILING_DIRECTORIES", "/private/tmp")
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    /// The settings that make `vyne` the tool for one run, as Vyne's own runs give them.
    fn tool_settings(&self, key: &str, arguments: &str) -> Vec<String> {
        vec![
            format!("--config=merge-tools.vyne.program=\"{VYNE}\""),
            format!("--config=merge-tools.vyne.{key}={arguments}"),
            "--tool=vyne".to_owned(),
        ]
    }
}

/// Runs jj with the tool, and what Vyne's own runs say of it in the environment.
fn jj_with_tool(
    place: &Place,
    verbs: &[&str],
    settings: &[String],
    environment: &[(&str, String)],
) -> Child {
    let mut command = place.jj(verbs);
    command
        .args(settings)
        .env("VYNE_SOCKET", place.socket())
        .env("VYNE_NO_INIT", "1")
        .env("VYNE_STATE_DIR", place.directory.join("state"))
        .env("VYNE_DATA_DIR", place.directory.join("data"))
        .env("VYNE_CONFIG_DIR", place.directory.join("config"))
        .stdin(Stdio::null())
        .stdout(fs::File::create(place.directory.join("jj.out")).unwrap())
        .stderr(fs::File::create(place.directory.join("jj.err")).unwrap());
    for (name, value) in environment {
        command.env(name, value);
    }
    command.spawn().unwrap()
}

#[test]
fn jj_resolve_opens_the_merge_editor_with_jjs_labels_and_a_choice_resolves_the_conflict() {
    if !has_jj() {
        return;
    }
    let place = Place::new("jjr");
    place.jj_init();
    let file = place.jj_repository().join("a.txt");
    fs::write(&file, "top\none\nend\n").unwrap();
    place.jj_run(&["describe", "-m", "base side"]);
    place.jj_run(&["new", "-m", "left side"]);
    fs::write(&file, "top\nLEFT\nend\n").unwrap();
    place.jj_run(&[
        "new",
        "description(substring:\"base side\")",
        "-m",
        "right side",
    ]);
    fs::write(&file, "top\nRIGHT\nend\n").unwrap();
    place.jj_run(&[
        "new",
        "description(substring:\"left side\")",
        "description(substring:\"right side\")",
        "-m",
        "merge",
    ]);
    assert!(place.jj_run(&["resolve", "--list"]).contains("2-sided"));
    let (_server, mut client) = started(&place);
    let settings = place.tool_settings(
        "merge-args",
        "[\"mergetool\", \"$base\", \"$left\", \"$right\", \"$output\"]",
    );
    let labels = String::from_utf8_lossy(
        &place
            .jj(&["file", "show", "--", "root-file:\"a.txt\""])
            .output()
            .unwrap()
            .stdout,
    )
    .into_owned();
    assert!(labels.contains("\"left side\""), "{labels}");
    let mut tool = jj_with_tool(
        &place,
        &["resolve"],
        &[
            settings,
            vec!["--".to_owned(), "root-file:\"a.txt\"".to_owned()],
        ]
        .concat(),
        &[
            (
                "VYNE_JJ_ROOT",
                place
                    .jj_repository()
                    .canonicalize()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            ),
            ("VYNE_JJ_PATH", "a.txt".to_owned()),
            (
                "VYNE_JJ_LABELS",
                "base \"base side\"\nleft \"left side\"\nright \"right side\"".to_owned(),
            ),
        ],
    );
    // The panes, with jj's labels, are a window of their own; the mode line says it is jj's.
    assert!(
        lines_of(&mut client, "<<<<<<<", Duration::from_secs(60)),
        "the merge editor opened on the conflict"
    );
    assert!(
        lines_of(&mut client, "jj resolve", Duration::from_secs(10)),
        "and says it is jj resolve"
    );
    keyed(&mut client, &["C-c", "m", "O", "C-c", "C-c"]);
    assert_eq!(finished(&mut tool), Some(0), "jj took it as resolved");
    assert_eq!(
        place.jj_run(&["file", "show", "-r", "@", "--", "root-file:\"a.txt\""]),
        "top\nLEFT\nend\n",
        "{}",
        fs::read_to_string(place.directory.join("jj.err")).unwrap()
    );
    assert!(
        place
            .jj_run(&["log", "--no-graph", "-r", "@", "-T", "conflict"])
            .contains("false")
    );
}

#[test]
fn jj_split_i_opens_the_diff_editor_and_the_chosen_file_is_the_first_change() {
    if !has_jj() {
        return;
    }
    let place = Place::new("jjs");
    place.jj_init();
    place.jj_run(&["describe", "-m", "base"]);
    place.jj_run(&["new", "-m", "work"]);
    fs::write(
        place.jj_repository().join("a.rs"),
        "fn a() {\n    one();\n}\n",
    )
    .unwrap();
    fs::write(place.jj_repository().join("b.txt"), "plain\n").unwrap();
    let (_server, mut client) = started(&place);
    let settings = place.tool_settings("edit-args", "[\"diffedit\", \"$left\", \"$right\"]");
    let root = place
        .jj_repository()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let environment = [
        ("VYNE_JJ_ROOT", root),
        ("VYNE_JJ_VERB", "split".to_owned()),
        ("VYNE_JJ_REV", "@".to_owned()),
    ];
    let verbs = ["split", "--interactive", "--revision=@", "--message="];
    // Cancelled: jj stops and nothing changes.
    let mut tool = jj_with_tool(&place, &verbs, &settings, &environment);
    assert!(
        lines_of(&mut client, "Syntax items", Duration::from_secs(60)),
        "the diff editor opened"
    );
    keyed(&mut client, &["C-c", "C-k"]);
    assert_eq!(finished(&mut tool), Some(1), "a cancelled choice stops jj");
    assert!(
        place
            .jj_run(&["log", "--no-graph", "-r", "@", "-T", "description"])
            .contains("work")
    );
    assert!(
        fs::read_to_string(place.directory.join("jj.err"))
            .unwrap()
            .contains("Failed to edit diff")
    );
    // Chosen: the first file, whole, is the first change.
    let mut tool = jj_with_tool(&place, &verbs, &settings, &environment);
    // Screens of the first run may still be on their way: the second one starts by reading.
    assert!(
        lines_of(
            &mut client,
            "Reading the change for the diff editor",
            Duration::from_secs(60)
        ),
        "the second run began"
    );
    assert!(
        lines_of(&mut client, "Syntax items", Duration::from_secs(60)),
        "the diff editor opened again"
    );
    keyed(&mut client, &["n", "f"]);
    assert!(
        lines_of(&mut client, "1 item · 3 lines", Duration::from_secs(10)),
        "the mode line counts what is chosen"
    );
    keyed(&mut client, &["C-c", "C-c"]);
    assert_eq!(
        finished(&mut tool),
        Some(0),
        "{}",
        fs::read_to_string(place.directory.join("jj.err")).unwrap()
    );
    let first = place.jj_run(&["diff", "--summary", "-r", "@-"]);
    let rest = place.jj_run(&["diff", "--summary", "-r", "@"]);
    assert!(
        first.contains("a.rs") && !first.contains("b.txt"),
        "{first}"
    );
    assert!(rest.contains("b.txt") && !rest.contains("a.rs"), "{rest}");
    assert_eq!(
        place
            .jj_run(&["log", "--no-graph", "-r", "@", "-T", "description"])
            .trim(),
        "work",
        "the second keeps the description"
    );
}
