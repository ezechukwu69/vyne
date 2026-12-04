//! Reading views again: the registry of modes, reload-view and reload-all-views.

use crate::common;

use std::fs;

use common::{A, Directory, Server, loaded, said, until};
use vyne_core::*;

/// The name of the buffer the window shows.
fn shown(s: &Server) -> String {
    let window = s.editor.session(A).unwrap().window();
    s.editor.buffer(window.buffer).unwrap().name().to_owned()
}

/// Answers the reads of files that revert asked for, with what they now hold.
fn answer_reads(s: &mut Server, text: &str) {
    let asked = std::mem::take(&mut s.asked);
    for effect in asked {
        if let Effect::ReadFile { request, path } = effect {
            let path = path.to_string_lossy().into_owned();
            s.send(loaded(request, &path, text, None));
        }
    }
    s.settle();
}

#[test]
fn reload_view_runs_the_command_a_mode_registered() {
    let mut s = Server::new();
    s.eval("(define-major-mode \"reload-test-mode\" \"Reload test\" \"A mode of a test.\" (list))")
        .unwrap();
    s.command("make", "C-c 3", "(set-major-mode! cx \"reload-test-mode\")");
    s.define("test-reload", "(message! cx \"did reload\")");
    s.eval("(define-reload! \"reload-test-mode\" \"test-reload\")")
        .unwrap();
    s.command("go", "C-c 1", "(run-command! cx \"reload-view\")");
    s.open(A, "/t/a.txt", "one");
    s.run("C-c 3");
    s.run("C-c 1");
    said(&mut s, "did reload");
}

#[test]
fn a_package_takes_its_registration_back() {
    let mut s = Server::new();
    s.eval("(define-reload! \"reload-test-mode\" \"first\")")
        .unwrap();
    s.eval(
        "(begin (%package-loading! \"p\") (define-reload! \"reload-test-mode\" \"second\") (%package-loading! #f))",
    )
    .unwrap();
    s.eval("(define-command \"probe\" \"test\" \"A probe.\" \"(probe cx)\" (lambda (cx) (message! cx (hash-try-get %reloads \"reload-test-mode\"))))")
        .unwrap();
    s.command(
        "probe-key",
        "C-c 2",
        "(message! cx (hash-ref %reloads \"reload-test-mode\"))",
    );
    s.run("C-c 2");
    said(&mut s, "second");
    s.eval("(%package-take-back! \"p\")").unwrap();
    s.run("C-c 2");
    said(&mut s, "first");
}

#[test]
fn reload_all_views_reads_what_changed_and_spares_what_is_edited() {
    let directory = Directory::with("reload-all", &["a"]);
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
    s.open(A, "/t/clean.txt", "one");
    s.open(A, "/t/edited.txt", "two");
    s.run("X");
    fs::write(directory.0.join("b"), "b").unwrap();
    s.open(A, "/t/clean.txt", "one");
    s.heard();
    s.run("C-x x G");
    answer_reads(&mut s, "uno");
    s.settle();
    let listing = {
        let mut dired = s
            .editor
            .buffers()
            .filter(|(_, b)| b.name().contains("vyne-"));
        dired
            .next()
            .expect("the listing is open")
            .1
            .buffer()
            .text()
            .to_string()
    };
    assert!(
        listing.lines().any(|line| line.ends_with(" b")),
        "{listing}"
    );
    assert_eq!(shown(&s), "clean.txt");
    assert_eq!(s.text(), "uno");
    said(
        &mut s,
        "Reloaded 1 view and 1 file; 1 file has unsaved changes",
    );
}
