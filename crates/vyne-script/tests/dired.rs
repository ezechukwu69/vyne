//! The directory editor, against a directory of its own on the disk.

use crate::common;

use std::fs;
use std::path::PathBuf;

use common::{A, Directory, Server, said, until};
use vyne_core::*;

/// A server showing the listing of the directory.
fn show(directory: &Directory) -> Server {
    let mut s = Server::new();
    s.send(Event::OpenFile {
        session: A,
        path: directory.0.clone(),
    });
    let request = s.asked.iter().find_map(|effect| match effect {
        Effect::ReadFile { request, .. } => Some(*request),
        _ => None,
    });
    s.send(Event::DirectoryFound {
        request: request.expect("the path is read"),
        path: directory.0.clone(),
    });
    until(&mut s, |s| {
        s.text().lines().count() > 1 && !s.text().contains("Listing...")
    });
    s
}

/// The marks and names of the listing's entries.
fn entries(s: &Server) -> Vec<String> {
    let text = s.text();
    let lines = text.lines().skip(1);
    lines
        .map(|line| format!("{}{}", &line[..1], &line[40..]))
        .collect()
}

#[test]
fn only_what_was_marked_and_confirmed_is_deleted() {
    let directory = Directory::with("dired-delete", &["a", "b"]);
    fs::create_dir(directory.0.join("c")).unwrap();
    let mut s = show(&directory);
    assert_eq!(entries(&s), [" a", " b", " c"], "{}", s.text());
    s.run("n m");
    assert_eq!(entries(&s), ["*a", " b", " c"]);
    // RET alone refuses, whatever was answered before and however prompts list.
    s.eval("(set-setting! 'history-order #t)").unwrap();
    s.run("D RET");
    said(&mut s, "Nothing deleted");
    // The list shown with the question goes once it is answered.
    let shown = |s: &Server| {
        let mut buffers = s.editor.buffers();
        buffers.any(|(_, buffer)| buffer.name() == "*file changes*")
    };
    assert!(!shown(&s));
    assert_eq!(directory.holds(), ["a=a", "b=b", "c="]);
    s.run("D");
    s.enter(A, "yes");
    s.run("RET");
    until(&mut s, |s| entries(s).len() == 2);
    said(&mut s, "1 file deleted");
    assert!(!shown(&s));
    assert_eq!(directory.holds(), ["b=b", "c="]);
    s.run("D RET");
    said(&mut s, "Nothing deleted");
    // A flag is deleted by x, and a mark is not.
    s.run("M-< n m d x");
    s.enter(A, "yes");
    s.run("RET");
    until(&mut s, |s| entries(s).len() == 1);
    assert_eq!(directory.holds(), ["b=b"], "{}", s.text());
}

#[test]
fn edited_names_rename_the_files_after_asking() {
    let directory = Directory::with("dired-rename", &["x", "y"]);
    let mut s = show(&directory);
    let before = s.text();
    // A line added is refused, and giving up puts the listing back.
    s.run("n C-x C-q C-e RET C-c C-c");
    said(&mut s, "Lines were added or removed");
    s.run("C-c C-k");
    assert_eq!(s.text(), before);
    // The directory is read again, in case it changed while the names were edited.
    until(&mut s, |s| {
        s.said.iter().any(|(_, line)| line == "No files renamed")
    });
    // Two names swapped.
    s.run("M-< n C-x C-q C-e DEL");
    s.enter(A, "y");
    s.run("C-n C-e DEL");
    s.enter(A, "x");
    s.run("C-c C-c RET");
    said(&mut s, "Nothing renamed");
    assert_eq!(directory.holds(), ["x=x", "y=y"]);
    s.run("C-c C-c");
    s.enter(A, "yes");
    s.heard();
    s.run("RET");
    until(&mut s, |s| {
        s.said.iter().any(|(_, line)| line == "2 files renamed")
    });
    assert_eq!(directory.holds(), ["x=y", "y=x"]);
    // Out of editing: m marks again rather than typing.
    s.run("M-< n m");
    assert_eq!(entries(&s), ["*x", " y"]);
}

#[test]
fn copying_writes_over_nothing() {
    let directory = Directory::with("dired-copy", &["a", "b"]);
    let mut s = show(&directory);
    s.run("n C");
    s.enter(A, "b");
    s.run("RET");
    said(&mut s, "Nothing was changed");
    s.run("C");
    s.enter(A, "z");
    s.run("RET");
    until(&mut s, |s| entries(s).len() == 3);
    assert_eq!(directory.holds(), ["a=a", "b=b", "z=a"]);
}

/// Positions are in bytes and names are cut by characters: both must agree.
#[test]
fn names_beyond_ascii_are_renamed_whole() {
    let directory = Directory::with("dired-accents-é", &["ä"]);
    let mut s = show(&directory);
    s.run("n C-x C-q C-e DEL");
    s.enter(A, "öö");
    s.run("C-c C-c");
    s.enter(A, "yes");
    s.run("RET");
    until(&mut s, |s| entries(s) == [" öö"]);
    assert_eq!(directory.holds(), ["öö=ä"]);
}

#[test]
fn renaming_moves_one_file_or_the_marked_ones_into_a_directory() {
    let directory = Directory::with("dired-move", &["a", "b"]);
    fs::create_dir(directory.0.join("sub")).unwrap();
    let mut s = show(&directory);
    s.run("n R");
    s.enter(A, "c");
    s.run("RET");
    until(&mut s, |s| entries(s) == [" b", " c", " sub"]);
    assert_eq!(directory.holds(), ["b=b", "c=a", "sub="]);
    s.run("M-< n m m R");
    s.enter(A, "sub/");
    s.run("RET");
    until(&mut s, |s| entries(s) == [" sub"]);
    let inside = directory.0.join("sub");
    assert_eq!(fs::read_to_string(inside.join("b")).unwrap(), "b");
    assert_eq!(fs::read_to_string(inside.join("c")).unwrap(), "a");
}

#[test]
fn a_changed_directory_is_listed_again_and_marks_stay() {
    let directory = Directory::with("dired-watch", &["b", "c"]);
    let mut s = show(&directory);
    let watched: Vec<PathBuf> = s.editor.watched().into_iter().collect();
    assert_eq!(watched, std::slice::from_ref(&directory.0));
    s.run("n m d");
    assert_eq!(entries(&s), ["*b", "Dc"]);
    fs::write(directory.0.join("a"), "a").unwrap();
    s.send(Event::DirectoryChanged {
        path: directory.0.clone(),
    });
    until(&mut s, |s| entries(s) == [" a", "*b", "Dc"]);
    // A file that goes takes its mark along, and one of its name starts without.
    fs::remove_file(directory.0.join("b")).unwrap();
    s.run("g");
    until(&mut s, |s| entries(s) == [" a", "Dc"]);
    fs::write(directory.0.join("b"), "b").unwrap();
    s.run("g");
    until(&mut s, |s| entries(s) == [" a", " b", "Dc"]);
}

/// What lets a listing be rewritten lets nothing be written into *messages*.
#[test]
fn messages_stay_read_only_whatever_a_command_says() {
    let mut s = Server::new();
    s.command("speak", "C-t", "(message! cx \"hello\")");
    s.command("log", "C-o", "(display-buffer cx \"*messages*\")");
    s.command(
        "force",
        "C-z",
        "(inhibit-read-only! cx) (set-buffer-read-only! cx #f) (replace! cx 0 0 \"forced\")",
    );
    s.run("C-t C-o C-z");
    s.enter(A, "typed");
    s.settle();
    let text = s.text();
    assert!(text.contains("hello"), "{text}");
    assert!(
        !text.contains("forced") && !text.contains("typed"),
        "{text}"
    );
}
