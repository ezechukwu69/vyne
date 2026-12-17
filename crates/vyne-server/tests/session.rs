//! The session: what Vyne had open when it last stopped, kept in the file of workspaces
//! and brought back as the setting `session-restore` says. See `docs/site/sessions.md`.

use crate::common;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use common::{Directory, TestClient, isolated};
use vyne_protocol::*;
use vyne_server::{Options, Server};

/// A server that keeps its session in `file`, bringing it back as `how` says.
fn start(file: &Path, how: &str) -> Server {
    isolated(Options {
        workspaces: Some(file.to_owned()),
        scheme: Some(format!("(set-setting! 'session-restore '{how})")),
        ..Options::default()
    })
    .unwrap()
}

fn client(server: &Server) -> TestClient {
    let capabilities = Capabilities {
        elements: vec!["surface".to_owned(), SPLIT.to_owned()],
        ..Capabilities::default()
    };
    TestClient::declaring(server, Attach::New, capabilities).unwrap()
}

/// A window's buffer, cursor line and column, and whether it has the focus; and the
/// divides of its splits.
type Shown = (String, u64, u64, bool);
type Seen = (Vec<Shown>, Vec<String>);

/// Each window's buffer, cursor and whether it has the focus, and how the splits divide.
fn layout(client: &TestClient) -> Seen {
    fn walk(element: &Element, windows: &mut Vec<Shown>, divides: &mut Vec<String>) {
        match element {
            Element::Window(w) => {
                windows.push((w.name.clone(), w.cursor.line, w.cursor.column, w.focused));
            }
            Element::Node(node) => {
                if let Some(Value::Text(divide)) = node.attributes.get(DIVIDE) {
                    divides.push(divide.clone());
                }
                for child in &node.children {
                    walk(child, windows, divides);
                }
            }
        }
    }
    let (mut windows, mut divides) = (Vec::new(), Vec::new());
    walk(
        &client.view.as_ref().unwrap().root,
        &mut windows,
        &mut divides,
    );
    (windows, divides)
}

fn eventually(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "never: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Stops a server the way a quit does, once its files are written.
fn quit(a: &mut TestClient, server: Server) {
    a.send(Request::Shutdown { force: true });
    a.ends();
    server.wait().unwrap();
}

/// A first run that leaves two windows and a second workspace, and what it looked like.
fn first_run(file: &Path, one: &str, two: &str) -> Seen {
    let server = start(file, "ask");
    let mut a = client(&server);
    a.show(one);
    a.run("C-n C-n C-f");
    a.run("C-x 3");
    a.show(two);
    a.run("C-n");
    a.run("C-x t 2");
    a.press("n o t e s RET");
    a.settle();
    a.show(one);
    a.run("C-x t o");
    let seen = layout(&a);
    quit(&mut a, server);
    seen
}

#[test]
fn a_session_saved_by_one_server_is_restored_by_the_next_with_the_same_layout() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/workspaces.json"));
    let one = d.file("one", "a\nbb\nccc\ndddd\n");
    let two = d.file("two", "w\nxx\nyyy\n");
    let before = first_run(&file, &one, &two);
    assert_eq!(before.0.len(), 2, "{before:?}");
    assert_eq!(before.1.len(), 1, "{before:?}");

    // Asked, it is offered on the start screen as its first action, and RET takes it.
    let server = start(&file, "ask");
    let mut a = client(&server);
    a.send(Request::Command {
        name: "start-screen-at-start".to_owned(),
    });
    a.until(|a| {
        a.surfaces
            .values()
            .any(|surface| format!("{surface:?}").contains("Restore last session"))
    });
    let tree = a
        .surfaces
        .values()
        .map(|s| format!("{s:?}"))
        .next()
        .unwrap();
    let restore = tree.find("Restore last session").unwrap();
    for other in ["Open file", "Open project", "Start an agent"] {
        assert!(
            restore < tree.find(other).unwrap(),
            "it is not the first: {other}"
        );
    }
    a.run("RET");
    a.until(|a| layout(a) == before);
    assert_eq!(layout(&a), before);
    // The workspace left is there, and the file it showed is open in it.
    a.run("C-x t o");
    a.until(|a| layout(a).0.len() == 1);
    assert_eq!(layout(&a).0[0].0, "one");
    quit(&mut a, server);
}

#[test]
fn nothing_is_restored_but_what_was_asked_for_unless_the_setting_is_always() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/workspaces.json"));
    let one = d.file("one", "a\nbb\nccc\ndddd\n");
    let two = d.file("two", "w\nxx\nyyy\n");
    let before = first_run(&file, &one, &two);

    for how in ["ask", "never"] {
        let server = start(&file, how);
        let mut a = client(&server);
        assert_eq!(layout(&a).0.len(), 1, "{how}");
        assert_eq!(layout(&a).0[0].0, "*scratch*", "{how}");
        // The start screen offers it for ask only.
        a.send(Request::Command {
            name: "start-screen-at-start".to_owned(),
        });
        a.settle();
        let offered = a
            .surfaces
            .values()
            .any(|surface| format!("{surface:?}").contains("Restore last session"));
        assert_eq!(offered, how == "ask", "{how}");
        // The command works for either.
        a.send(Request::Command {
            name: "session-restore".to_owned(),
        });
        a.until(|a| layout(a) == before);
        a.hear("Restored the last session");
        // Nothing is left to restore a second time.
        a.send(Request::Command {
            name: "session-restore".to_owned(),
        });
        a.hear("There is no earlier session to restore");
        quit(&mut a, server);
    }

    // Always has it back before anyone asks.
    let server = start(&file, "always");
    let mut a = client(&server);
    a.until(|a| layout(a) == before);
    quit(&mut a, server);
}

#[test]
fn a_file_that_is_gone_is_skipped_without_a_word() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/workspaces.json"));
    let one = d.file("one", "a\nbb\nccc\ndddd\n");
    let two = d.file("two", "w\nxx\nyyy\n");
    first_run(&file, &one, &two);
    fs::remove_file(&two).unwrap();

    let server = start(&file, "ask");
    let mut a = client(&server);
    a.send(Request::Command {
        name: "session-restore".to_owned(),
    });
    a.hear("Restored the last session");
    a.until(|a| layout(a).0.iter().any(|window| window.0 == "one"));
    a.settle();
    // The window of the file that is gone shows what a window shows with nothing.
    assert!(layout(&a).0.iter().all(|window| window.0 != "two"));
    assert!(
        a.said.iter().all(|said| !said.contains("two")),
        "{:?}",
        a.said
    );
    quit(&mut a, server);
}

#[test]
fn restoring_leaves_the_file_given_at_the_start_in_front() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/workspaces.json"));
    let one = d.file("one", "a\nbb\nccc\ndddd\n");
    let two = d.file("two", "w\nxx\nyyy\n");
    let given = d.file("given", "g\n");
    first_run(&file, &one, &two);

    for how in ["always", "ask"] {
        let server = start(&file, how);
        let mut a = client(&server);
        a.show(&given);
        if how == "ask" {
            // Nothing was restored, and the file is the only one open.
            assert_eq!(layout(&a).0.len(), 1);
            a.send(Request::Command {
                name: "session-restore".to_owned(),
            });
            a.hear("Restored the last session");
        }
        a.settle();
        // The window with the focus shows it, and the rest of the session is there.
        a.until(|a| {
            layout(a)
                .0
                .iter()
                .any(|window| window.3 && window.0 == "given")
        });
        a.until(|a| layout(a).0.len() == 2);
        quit(&mut a, server);
        // What is kept from now on is that, so that the next run begins as this one ended.
        let written = fs::read_to_string(&file).unwrap();
        assert!(written.contains("given"), "{how}: {written}");
        // Put back as it was for the next.
        first_run(&file, &one, &two);
    }
}

#[test]
fn a_session_not_restored_is_not_written_over_by_an_empty_one() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/workspaces.json"));
    let one = d.file("one", "a\n");
    let two = d.file("two", "b\n");
    first_run(&file, &one, &two);
    let kept = fs::read_to_string(&file).unwrap();

    // A run that opens nothing, and stops.
    let server = start(&file, "ask");
    let mut a = client(&server);
    a.run("C-x C-s");
    quit(&mut a, server);
    assert_eq!(fs::read_to_string(&file).unwrap(), kept);

    // Forgotten, the next save of nothing is what is kept.
    let server = start(&file, "ask");
    let mut a = client(&server);
    a.send(Request::Command {
        name: "session-forget".to_owned(),
    });
    a.hear("Forgot the last session");
    quit(&mut a, server);
    assert!(!fs::read_to_string(&file).unwrap().contains("one"));
    let server = start(&file, "ask");
    let mut a = client(&server);
    a.send(Request::Command {
        name: "session-restore".to_owned(),
    });
    a.hear("There is no earlier session to restore");
    quit(&mut a, server);
}

#[test]
fn session_save_writes_the_file_at_once_and_atomically() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/workspaces.json"));
    let one = d.file("one", "a\n");
    let server = start(&file, "ask");
    let mut a = client(&server);
    a.show(&one);
    a.send(Request::Command {
        name: "session-save".to_owned(),
    });
    a.hear("Session saved");
    eventually("the session is written", || {
        fs::read_to_string(&file).is_ok_and(|text| text.contains("one"))
    });
    // Written whole, beside nothing left over from writing it.
    serde_json::from_str::<serde_json::Value>(&fs::read_to_string(&file).unwrap()).unwrap();
    let beside: Vec<_> = fs::read_dir(file.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(beside, ["workspaces.json"]);
    quit(&mut a, server);
}
