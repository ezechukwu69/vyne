//! What Git says of files, through a running server and real repositories. Passes
//! without doing anything where there is no `git`.

use crate::common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use common::*;
use vyne_server::Options;

/// Runs Git as a user with no settings of their own would.
fn git(directory: &Path, arguments: &[&str]) {
    let mut git = Command::new("git");
    git.arg("-C").arg(directory);
    for setting in [
        "user.name=Tester",
        "user.email=tester@example.invalid",
        "commit.gpgsign=false",
    ] {
        git.args(["-c", setting]);
    }
    git.args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    assert!(git.status().unwrap().success(), "git {arguments:?}");
}

/// A repository with one file committed, or nothing where there is no Git.
fn repository(contents: &str) -> Option<(Directory, String)> {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("no git, so nothing is tested");
        return None;
    }
    let d = Directory::new();
    git(&d.0, &["init", "--quiet", "--initial-branch=main"]);
    let file = d.file("file", contents);
    git(&d.0, &["add", "file"]);
    git(&d.0, &["commit", "--quiet", "-m", "first"]);
    Some((d, file))
}

/// The lines marked in the window, and how.
fn marks(client: &TestClient) -> Vec<(u64, &str)> {
    let changes = client.window().changes.iter();
    changes.map(|one| (one.line, one.kind.as_str())).collect()
}

#[track_caller]
fn marked(client: &mut TestClient, wanted: &[(u64, &str)]) {
    client.until(|client| marks(client) == wanted);
}

#[test]
fn lines_changed_since_the_last_commit_are_marked() {
    let Some((d, file)) = repository("a\nb\nc\nd\ne\n") else {
        return;
    };
    let server = server();
    let mut client = TestClient::new(&server);
    client.show(&file);

    client.run("x");
    marked(&mut client, &[(0, "changed")]);
    // The third line goes, which the one after it says.
    client.run("C-n C-n C-a C-k C-k");
    marked(&mut client, &[(0, "changed"), (2, "removed")]);
    client.run("M-> y RET z RET");
    let all = [(0, "changed"), (2, "removed"), (4, "added"), (5, "added")];
    marked(&mut client, &all);

    // Saving changes nothing of what differs from the commit.
    client.run("C-x C-s");
    client.hear("Wrote ");
    marked(&mut client, &all);

    // A commit made outside the editor is seen without anything being typed.
    git(&d.0, &["commit", "--quiet", "-am", "second"]);
    marked(&mut client, &[]);

    // Lines gone from the end are marked on the last.
    client.run("M-> C-p C-a C-k C-k");
    marked(&mut client, &[(4, "removed-after")]);

    // A file Git does not track has nothing marked, nor one outside a repository.
    let other = Directory::new();
    for file in [d.file("untracked", "a\n"), other.file("outside", "a\n")] {
        client.show(&file);
        client.run("x");
        thread::sleep(Duration::from_millis(500));
        client.run("y");
        assert_eq!(marks(&client), []);
    }
    // And one to be committed is all new.
    let added = d.file("added", "a\nb\n");
    git(&d.0, &["add", "added"]);
    client.show(&added);
    marked(&mut client, &[(0, "added"), (1, "added")]);
    server.stop().unwrap();
}

/// The text of the window's status line.
fn status(client: &TestClient) -> String {
    let parts = client.window().status.iter();
    let parts: Vec<&str> = parts.map(|part| part.text.as_str()).collect();
    parts.join(" | ")
}

#[test]
fn changes_are_counted_gone_between_shown_and_put_back() {
    let Some((_d, file)) = repository("a\nb\nc\nd\ne\nf\n") else {
        return;
    };
    // The counts are the classic style's to show.
    let server = isolated(Options {
        spawn: Arc::new(Silent),
        scheme: Some("(set-setting! 'status-line-style 'classic)".to_owned()),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    client.show(&file);
    client.until(|client| status(client).contains("main"));

    // A line changed, one gone and one new.
    client.run("x C-n C-n C-a C-k C-k M-> g RET");
    let all = [(0, "changed"), (2, "removed"), (5, "added")];
    marked(&mut client, &all);
    client.until(|client| status(client).contains("main +1 ~1 -1"));

    let line = |client: &TestClient| client.window().cursor.line;
    client.run("M-< C-x v ]");
    assert_eq!(line(&client), 2);
    client.run("C-x v ]");
    assert_eq!(line(&client), 5);
    client.run("C-x v ]");
    assert_eq!(line(&client), 0);
    client.run("C-x v [");
    assert_eq!(line(&client), 5);
    client.run("C-x v [");
    assert_eq!(line(&client), 2);

    // What the line gone said is shown, and put back as one step.
    client.run("C-x v =");
    client.until(|client| client.window().name == "*change*");
    let gone = client.text();
    assert!(
        gone.lines()
            .any(|line| line.starts_with('┆') && line.ends_with('c')),
        "{gone}"
    );
    client.run("q");
    client.until(|client| client.window().name == "file");
    client.run("C-x v u");
    client.hear("Put back");
    marked(&mut client, &[(0, "changed"), (6, "added")]);
    assert!(
        client.text().starts_with("xa\nb\nc\nd"),
        "{}",
        client.text()
    );
    client.run("C-/");
    marked(&mut client, &all);

    client.run("M-< C-n C-x v u");
    client.hear("No change at the cursor");
    server.stop().unwrap();
}

/// What a file prompt says beside each name it offers.
fn offered(client: &TestClient) -> Vec<(String, String)> {
    let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
    let candidates = prompt.into_iter().flat_map(|prompt| &prompt.candidates);
    candidates
        .map(|one| (one.text.clone(), one.note.clone()))
        .collect()
}

/// Whether the line of a name in a listing has this in the column before the mode.
fn listed(client: &TestClient, name: &str, column: char) -> bool {
    let text = client.text();
    let mut lines = text.lines();
    lines.any(|line| line.ends_with(&format!("  {name}")) && line.chars().nth(1) == Some(column))
}

#[test]
fn q_closes_the_change_shown_under_evil() {
    let Some((_d, file)) = repository("a\n") else {
        return;
    };
    let server = server();
    let mut client = TestClient::new(&server);
    client.show(&file);
    client.run("M-x e v i l - m o d e RET");
    client.run("x i b ESC");
    marked(&mut client, &[(0, "changed")]);
    client.run("C-x v =");
    client.until(|client| client.window().name == "*change*");
    client.run("q");
    client.until(|client| client.window().name == "file");
    server.stop().unwrap();
}

#[test]
fn changed_files_are_marked_where_files_are_listed() {
    let Some((d, file)) = repository("a\n") else {
        return;
    };
    fs::create_dir(d.0.join("sub")).unwrap();
    d.file("sub/inside", "a\n");
    d.file("same", "a\n");
    git(&d.0, &["add", "sub", "same"]);
    git(&d.0, &["commit", "--quiet", "-m", "second"]);
    d.file("sub/inside", "b\n");
    d.file("file", "b\n");
    d.file("new", "a\n");
    d.file("added", "a\n");
    git(&d.0, &["add", "added"]);

    let server = server();
    // The explorer is a surface, which only a client that says it draws one is sent.
    let drawing = vyne_protocol::Capabilities {
        elements: vec!["surface".to_owned()],
        ..Default::default()
    };
    let mut client = TestClient::declaring(&server, vyne_protocol::Attach::New, drawing).unwrap();
    client.show(&file);
    client.run("C-x C-f");
    // The list comes first, and what Git says of it after.
    let marked = |client: &TestClient, name: &str| {
        let found = offered(client);
        found
            .iter()
            .any(|(text, note)| text == name && note.starts_with("modified"))
    };
    client.until(|client| marked(client, "file"));
    let found = offered(&client);
    for (name, state) in [
        ("file", "modified"),
        ("new", "untracked"),
        ("added", "added"),
        ("sub/", "modified"),
    ] {
        let note = found.iter().find(|(text, _)| text == name);
        let note = note.unwrap_or_else(|| panic!("no {name} in {found:?}"));
        assert!(note.1.starts_with(state), "{name}: {note:?}");
    }
    let same = found.iter().find(|(text, _)| text == "same").unwrap();
    assert!(!same.1.contains("modified"), "{same:?}");

    // So do the names of the project's files.
    client.run("C-g C-x p f");
    client.until(|client| marked(client, "sub/inside"));
    let found = offered(&client);
    for (name, state) in [("file", "modified"), ("new", "untracked"), ("same", "")] {
        let note = found.iter().find(|(text, _)| text == name).unwrap();
        assert!(note.1.starts_with(state), "{name}: {note:?}");
    }

    client.run("C-g C-x d RET");
    client.until(|client| listed(client, "file", 'M'));
    for (name, column) in [("new", '?'), ("added", 'A'), ("sub", 'M'), ("same", ' ')] {
        assert!(listed(&client, name, column), "{name}: {}", client.text());
    }
    // Letters written after a listing is drawn leave the cursor where it was.
    client.run("C-n C-n");
    let cursor = client.window().cursor;
    // A commit made elsewhere takes the marks off, with no key to ask for it.
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "--quiet", "-m", "all"]);
    client.until(|client| listed(client, "file", ' ') && listed(client, "new", ' '));
    assert_eq!(client.window().cursor, cursor);

    // The explorer writes the letters after names.
    d.file("file", "c\n");
    d.file("newer", "a\n");
    client.run("M-x e x p l o r e r RET");
    client.until(|client| {
        let shown = format!("{:?}", client.surfaces);
        shown.contains("file  M") && shown.contains("newer  ?")
    });
    server.stop().unwrap();
}

/// Everything a repository's configuration could have Git run is there to be run.
#[test]
fn a_repository_runs_nothing_of_its_own() {
    let Some((d, file)) = repository("a\nb\n") else {
        return;
    };
    let ran = d.0.join("ran");
    let script = d.file("run", &format!("#!/bin/sh\necho \"$0\" >> {ran:?}\ncat\n"));
    let hooks = d.0.join("hooks");
    fs::create_dir(&hooks).unwrap();
    let hook = hooks.join("post-index-change");
    fs::copy(&script, &hook).unwrap();
    for path in [Path::new(&script), &hook] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    d.file(".gitattributes", "* filter=own diff=own\n");
    for (name, value) in [
        ("core.fsmonitor", script.as_str()),
        ("core.hooksPath", hooks.to_str().unwrap()),
        ("filter.own.clean", script.as_str()),
        ("filter.own.smudge", script.as_str()),
        ("diff.own.textconv", script.as_str()),
        ("diff.external", script.as_str()),
    ] {
        git(&d.0, &["config", name, value]);
    }
    // Newer than the index says, so that Git would look at it again.
    fs::write(&file, "a\nc\n").unwrap();

    let server = server();
    let mut client = TestClient::new(&server);
    client.show(&file);
    marked(&mut client, &[(1, "changed")]);
    // Listing what has changed asks Git to look at the files themselves.
    client.run("C-x d RET");
    client.until(|client| listed(client, "file", 'M'));
    client.run("C-x C-f");
    client.until(|client| !offered(client).is_empty());
    assert!(!ran.exists(), "{:?}", fs::read_to_string(&ran));
    server.stop().unwrap();

    // The same repository does run them when Git is asked as usual.
    git(&d.0, &["status"]);
    assert!(ran.exists());
}
