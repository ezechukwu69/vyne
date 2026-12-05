//! The results buffer of the `search` package: drawn as headers over stretches of lines,
//! edited in place, and replaced in, with one undo.

use crate::common;

use std::fs;

use common::{Directory, TestClient};
use vyne_server::{Options, Server};

fn start(directory: &str) -> Server {
    let scheme = format!(
        "(define-command \"open-results\" \"searching\" \"Open.\" \"C-c 7\"
           (lambda (cx) (search-open! cx \"{directory}\" \"needle\")))
         (bind-key \"C-c 7\" \"open-results\")"
    );
    common::isolated(Options {
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap()
}

fn project() -> (Directory, String) {
    let d = Directory::new();
    fs::create_dir(d.0.join(".git")).unwrap();
    let a = d.file(
        "a.txt",
        "one\ntwo needle\nthree\nfour\nfive\nsix\nseven needle\n",
    );
    d.file("b.txt", "needle here\n");
    (d, a)
}

#[test]
fn results_are_headers_over_stretches_that_join_and_edits_reach_the_files() {
    let (d, a) = project();
    let server = start(&d.0.display().to_string());
    let mut client = TestClient::new(&server);
    client.show(&a);
    client.run("C-c 7");
    client.until(|c| c.text().contains("b.txt"));
    let shown = client.text();
    assert!(
        shown.starts_with("Search \"needle\" in ")
            && shown
                .lines()
                .next()
                .unwrap()
                .ends_with(" · 2 files · 3 matches"),
        "{shown}"
    );
    assert!(
        shown.contains("▾ a.txt  2 matches\n     1  one\n     2  two needle\n     3  three\n"),
        "{shown}"
    );
    // Lines 4 and 5 are far from both matches, so there is a gap, not all lines.
    assert!(
        shown.contains("     3  three\n       ⋯\n     6  six\n     7  seven needle"),
        "{shown}"
    );
    assert!(
        shown.contains("▾ b.txt  1 match\n     1  needle here"),
        "{shown}"
    );

    // Edit: a changed line is shown, asked about and made in the file's buffer.
    client.run("M-x p r o j e c t - r e s u l t s - e d i t RET");
    client.run("M-< C-n C-n C-n C-n C-n C-n C-n C-e");
    client.run("!");
    client.run("C-c C-c");
    client.run("y e s RET");
    client.hear("Replaced in 1 line of 1 buffer");
    // The preview of the changes is a popup with the focus; put it away first.
    client.run("C-x w p");
    client.run("C-x b a . t x t RET");
    assert_eq!(
        client.text(),
        "one\ntwo needle\nthree\nfour\nfive\nsix\nseven needle!\n"
    );
}

#[test]
fn replacing_from_the_results_is_asked_about_and_undone_as_one() {
    let (d, a) = project();
    let b = d.0.join("b.txt");
    let server = start(&d.0.display().to_string());
    let mut client = TestClient::new(&server);
    client.show(&a);
    client.run("C-c 7");
    client.until(|c| c.text().contains("b.txt"));
    client.run("M-x p r o j e c t - r e s u l t s - r e p l a c e RET");
    client.run("p i n RET");
    // All matches, which is the first choice.
    client.run("RET");
    client.run("y e s RET");
    client.hear("Replaced in 3 lines of 2 buffers");
    // The preview of the changes is a popup with the focus; put it away first.
    client.run("C-x w p");
    client.run("C-x b a . t x t RET");
    assert_eq!(
        client.text(),
        "one\ntwo pin\nthree\nfour\nfive\nsix\nseven pin\n"
    );
    assert!(b.exists());
    client.run("C-x b * s e a r c h * RET");
    client.run("M-x p r o j e c t - r e s u l t s - u n d o RET");
    client.hear("Undid the replacement");
    // *search* came up as a popup too.
    client.run("C-x w p");
    client.run("C-x b a . t x t RET");
    assert_eq!(
        client.text(),
        "one\ntwo needle\nthree\nfour\nfive\nsix\nseven needle\n"
    );
}
