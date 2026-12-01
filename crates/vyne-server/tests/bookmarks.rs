//! Bookmarks through a running server: old files of them, places found again by their
//! text, directory listings, and the list to read and change, with Evil's marks.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use common::*;
use vyne_server::{Options, Server};

/// A server that keeps bookmarks in a directory, with more said in its init file.
fn start(d: &Directory, more: &str) -> (Server, TestClient) {
    let state = d.path("state");
    let init = d.file(
        "init.scm",
        &format!("(set-setting! 'project-state-directory \"{state}\")\n{more}"),
    );
    let options = Options {
        init: Some(init.into()),
        ..Options::default()
    };
    let server = Server::start(options).unwrap();
    let client = TestClient::new(&server);
    (server, client)
}

/// The text of the line with the cursor.
fn line(client: &TestClient) -> String {
    let window = client.window();
    let at = window.cursor.line - window.first_line;
    window.lines[at as usize].text.clone()
}

/// Waits for the cursor to be on a line of a buffer that holds a text.
#[track_caller]
fn on(client: &mut TestClient, name: &str, text: &str) {
    client.until(|client| client.window().name == name && line(client).contains(text));
}

#[test]
fn a_place_is_found_again_and_the_list_renames_and_takes_away() {
    let d = Directory::new();
    let file = d.file("code", "alpha\nbravo\ncharlie\n");
    let other = d.file("other", "x\n");
    // As an earlier Vyne kept them: four parts and nothing to know the line by.
    fs::create_dir(d.path("state")).unwrap();
    let kept = d.path("state/bookmarks");
    fs::write(&kept, format!("old\0{file}\x002\x000\0")).unwrap();

    let (server, mut client) = start(&d, "");
    client.show(&other);
    client.run("C-x r b RET");
    on(&mut client, "code", "bravo");
    client.run("C-n C-x r m RET");
    client.hear("Bookmark code set");
    // Both are in the new form, the old one as it was, for the user alone.
    let written = fs::read_to_string(&kept).unwrap();
    let new =
        format!("\u{1}2\0code\0{file}\x003\x000\0bravo\ncharlie\n\0old\0{file}\x002\x000\0\0");
    assert_eq!(written, new);
    let mode = fs::metadata(&kept).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    server.stop().unwrap();

    // Lines come above it while Vyne is not running.
    fs::write(&file, "one\ntwo\nalpha\nbravo\ncharlie\n").unwrap();
    let (server, mut client) = start(&d, "");
    client.show(&other);
    client.run("C-x r b RET");
    on(&mut client, "code", "charlie");

    // The list, with the cursor on the first.
    client.show(&other);
    client.run("C-x r l");
    on(&mut client, "*bookmarks*", "code");
    client.run("r DEL DEL DEL DEL s p o t RET");
    client.hear("code renamed to spot");
    on(&mut client, "*bookmarks*", "spot");
    // A name in use is not taken over.
    client.run("r DEL DEL DEL DEL o l d RET");
    client.hear("There is already one called old");
    // Flagged, then taken back, then the other one flagged and taken away.
    client.run("d");
    on(&mut client, "*bookmarks*", "old");
    client.run("C-p u d x");
    client.hear("Took away 1");
    let written = fs::read_to_string(&kept).unwrap();
    assert!(written.contains("\0spot\0") && !written.contains("\0old\0"));
    // The cursor is left on the one that remains.
    client.run("RET");
    on(&mut client, "code", "charlie");
    server.stop().unwrap();
}

#[test]
fn a_file_of_a_listing_is_come_back_to() {
    let d = Directory::new();
    let inside = d.path("inside");
    fs::create_dir(&inside).unwrap();
    let zulu = d.file("inside/zulu", "");
    let (server, mut client) = start(&d, "");
    client.show(&zulu);
    client.run("C-x d RET");
    client.until(|client| {
        client.window().name == format!("{inside}/") && client.text().contains("zulu")
    });
    client.run("n");
    on(&mut client, &format!("{inside}/"), "zulu");
    client.run("C-x r m RET");
    client.hear("Bookmark inside set");
    server.stop().unwrap();

    // A file that sorts before it comes, and the bookmark goes to the file.
    d.file("inside/middle", "");
    let (server, mut client) = start(&d, "");
    client.run("C-x r b RET");
    on(&mut client, &format!("{inside}/"), "zulu");
    server.stop().unwrap();
}

#[test]
fn a_bookmark_follows_a_directory_renamed_in_a_listing() {
    let d = Directory::new();
    fs::create_dir_all(d.path("work/inside")).unwrap();
    let zulu = d.file("work/inside/zulu", "one\ntwo\n");
    let work = d.path("work");
    let (server, mut client) = start(&d, "");
    client.show(&zulu);
    client.run("C-n C-x r m RET");
    client.hear("Bookmark zulu set");
    client.show(&d.file("work/top", ""));
    client.run("C-x d RET");
    client.until(|client| {
        client.window().name == format!("{work}/") && client.text().contains("inside")
    });
    client.run("n R o u t s i d e RET");
    client.hear("1 file moved");
    client.run("C-x r b RET");
    // The buffer opened before the rename is still there, under its old path.
    on(&mut client, "zulu<2>", "two");
    let kept = fs::read_to_string(d.path("state/bookmarks")).unwrap();
    assert!(
        kept.contains(&format!("\0{work}/outside/zulu\0")),
        "{kept:?}"
    );
    server.stop().unwrap();
}

#[test]
fn evil_lists_its_capital_marks_and_takes_them_away() {
    let d = Directory::new();
    let file = d.file("noted", "one\ntwo\n");
    let (server, mut client) = start(&d, "(set-setting! 'evil #t)\n");
    client.show(&file);
    client.run("j m A g g m B");
    client.run(": m a r k s RET");
    // B was set last and is first. j and k move, as in other listings.
    on(&mut client, "*evil-marks*", "B");
    client.run("j");
    on(&mut client, "*evil-marks*", "A");
    client.run("RET");
    on(&mut client, "noted", "two");
    client.run(": m a r k s RET");
    on(&mut client, "*evil-marks*", ":");
    client.run("g g j d x");
    client.hear("Took away 1");
    client.run("q");
    on(&mut client, "noted", "two");
    client.run("g g ' B");
    client.hear("Mark not set");
    // The command takes them away too, in the buffer they were set in as well.
    client.run(": d e l m a r k s SPC A RET");
    client.run("' A");
    client.hear("Mark not set");
    client.run(": b o o k m a r k s RET");
    client.until(|client| client.window().name == "*bookmarks*");
    server.stop().unwrap();
}
