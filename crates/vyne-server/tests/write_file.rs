//! Writing a buffer to another file, on this machine's files.

use crate::common;

use std::fs;
use std::os::unix::fs::symlink;
use std::time::Duration;

use common::*;
use vyne_server::{Options, Recovery};

/// Writes the window's buffer to what the prompt's input is replaced with.
fn write_to(client: &mut TestClient, path: &str) {
    client.run("C-x C-w C-a C-k");
    client.send(vyne_protocol::Request::Text {
        text: path.to_owned(),
    });
    client.run("M-RET");
}

fn label(client: &TestClient) -> Option<&str> {
    let prompt = client.view.as_ref()?.prompt.as_ref()?;
    Some(&prompt.label)
}

#[test]
fn a_buffer_is_written_to_another_file_and_visits_it() {
    let d = Directory::new();
    let old = d.file("old", "text\r\n");
    let there = d.file("there", "theirs");
    fs::create_dir(d.0.join("sub")).unwrap();
    symlink("sub", d.0.join("link")).unwrap();
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&old);
    let mut b = TestClient::new(&server);
    b.show(&old);

    // Through a link: the buffer visits the file's true path. Line endings are kept.
    write_to(&mut a, &d.path("link/new"));
    a.hear(&format!("Wrote {}", d.path("sub/new")));
    assert_eq!(fs::read_to_string(d.0.join("sub/new")).unwrap(), "text\r\n");
    a.until(|client| client.window().name == "new");
    // The other session sees the new name, and saves to the new file.
    b.until(|client| client.window().name == "new");
    b.run("! C-x C-s");
    b.hear(&format!("Wrote {}", d.path("sub/new")));
    assert_eq!(
        fs::read_to_string(d.0.join("sub/new")).unwrap(),
        "!text\r\n"
    );
    assert_eq!(fs::read_to_string(&old).unwrap(), "text\r\n");

    // A file that is there is only replaced once the answer is yes.
    write_to(&mut a, &there);
    let question = format!("File {there} exists; overwrite? ");
    assert_eq!(label(&a), Some(question.as_str()));
    a.run("RET");
    a.hear("Not written");
    assert_eq!(fs::read_to_string(&there).unwrap(), "theirs");
    write_to(&mut a, &there);
    a.run("y RET");
    a.hear(&format!("Wrote {there}"));
    assert_eq!(fs::read_to_string(&there).unwrap(), "!text\r\n");
    a.until(|client| client.window().name == "there");

    // Another buffer's file is not taken, however its path is spelled.
    a.show(&old);
    write_to(&mut a, &d.path("sub/../there"));
    a.hear(&format!("Buffer there is visiting {there}"));

    // Failures leave the buffer where it was.
    write_to(&mut a, &d.path("sub"));
    a.hear("it is a directory");
    write_to(&mut a, &d.path("none/new"));
    a.hear(&format!("cannot write {}", d.path("none/new")));
    assert_eq!(a.window().name, "old");
    a.run("? C-x C-s");
    a.hear(&format!("Wrote {old}"));
}

#[test]
fn the_recovery_copy_follows_the_buffer() {
    let d = Directory::new();
    let old = d.file("old", "");
    let kept = d.0.join("kept");
    let options = Options {
        recovery: Some(Recovery {
            directory: kept.clone(),
            every: Duration::from_secs(1),
        }),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    a.show(&old);
    a.run("a");
    // The names of the files whose text is copied, with the copies' text.
    let copies = || -> Vec<(String, String)> {
        let Ok(entries) = fs::read_dir(&kept) else {
            return Vec::new();
        };
        let mut copies: Vec<(String, String)> = entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let name = entry.file_name().into_string().ok()?;
                let (name, _) = name.split_once('~')?;
                let text = fs::read_to_string(entry.path()).ok()?;
                Some((name.to_owned(), text))
            })
            .collect();
        copies.sort();
        copies
    };
    let wait = |expected: &[(&str, &str)]| {
        let deadline = std::time::Instant::now() + LIMIT;
        loop {
            let found = copies();
            let found: Vec<(&str, &str)> = found
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str()))
                .collect();
            if found == expected {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "{found:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait(&[("old", "a")]);
    write_to(&mut a, &d.path("new"));
    a.hear("Wrote ");
    wait(&[]);
    a.run("b");
    wait(&[("new", "ab")]);
}
