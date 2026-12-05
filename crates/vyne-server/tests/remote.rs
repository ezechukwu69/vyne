//! Files on another machine, through the whole server: by a method of the test's own,
//! whose scripts run here, so that the real ones are tried.

use crate::common;

use std::fs;
use std::process::Command;

use common::{Directory, TestClient};
use vyne_server::Options;

#[test]
fn a_file_there_is_opened_saved_listed_and_worked_on() {
    let d = Directory::new();
    d.file("notes.txt", "text\n");
    let top = fs::canonicalize(&d.0).unwrap().display().to_string();
    let there = format!("/fake:h:{top}");
    let scheme = format!(
        "(add-remote-method! \"fake\" (list \"/bin/sh\" \"-c\"))
         (define-command \"there\" \"processes\" \"Run there.\" \"M-x t h e r e RET\"
           (lambda (cx) (run-compilation! cx \"ls; echo notes.txt:1:1: x; echo ran-$((6*7))\" \"{there}\")))
         (bind-key \"C-c z t\" \"there\")"
    );
    let server = common::isolated(Options {
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);

    a.show(&format!("{there}/notes.txt"));
    assert_eq!(a.window().name, "notes.txt");
    a.run("! C-x C-s");
    a.hear(&format!("Wrote {there}/notes.txt"));
    assert_eq!(
        fs::read_to_string(d.0.join("notes.txt")).unwrap(),
        "!text\n"
    );

    a.run("C-c z t");
    a.run("C-x b * c o m p i l a t i o n * RET");
    a.until(|client| client.text().contains("ran-42") && client.text().contains("notes.txt"));

    // A place in the output is a file over there.
    a.run("M-g e");
    a.until(|client| client.window().name == "notes.txt" && client.text().contains("!text"));

    a.open(&there);
    a.until(|client| client.text().contains("-rw") && client.text().contains("notes.txt"));

    let git = Command::new("git")
        .args(["-C", &top, "init", "-q"])
        .status();
    if git.is_ok_and(|status| status.success()) {
        a.show(&format!("{there}/notes.txt"));
        a.run("C-x g");
        a.until(|client| client.text().contains("Untracked"));
    }
}
