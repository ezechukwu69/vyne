//! Searching a project and replacing in what was found, from Scheme.

use crate::common;

use std::fs;

use common::{Directory, TestClient};
use vyne_server::{Options, Server};

/// Commands that start each step, and one that says as a message what the editor told
/// it, so that a test can hear it.
fn scheme(directory: &str) -> String {
    format!(
        "(define hits 0)
         (define (said cx . parts) (message! cx (apply string-append parts)))
         (define-command \"on-search\" \"searching\" \"Say what a search came to.\" \"M-x o n RET\"
           (lambda (cx)
             (let ((data (command-data cx)))
               (cond
                 ((equal? (car data) \"hits\")
                  (set! hits (+ hits (quotient (- (length data) 3) 6))))
                 ((equal? (car data) \"done\")
                  (said cx \"found \" (number->string hits) \" in \" (list-ref data 2)
                        \" files, \" (list-ref data 4)))
                 ((equal? (car data) \"plan\")
                  (said cx \"plan \" (list-ref data 2)))
                 ((equal? (car data) \"applied\")
                  (said cx \"applied \" (list-ref data 2) \" in \" (list-ref data 3) \" left \"
                        (number->string (quotient (- (length data) 4) 3))))
                 ((equal? (car data) \"undone\")
                  (said cx \"undone \" (list-ref data 2)))
                 ((equal? (car data) \"not-undone\")
                  (said cx \"not undone: \" (list-ref data 2)))))))
         (define-command \"go\" \"searching\" \"Search.\" \"M-x g o RET\"
           (lambda (cx)
             (set! hits 0)
             (project-search! cx 1 \"{directory}\" \"needle\" (list \"context\") \"on-search\")))
         (define-command \"go-and-stop\" \"searching\" \"Search, then end it.\" \"M-x g o - a RET\"
           (lambda (cx)
             (project-search! cx 1 \"{directory}\" \"needle\" (list) \"on-search\")
             (project-search-end! cx 1)))
         (define-command \"plan\" \"searching\" \"Plan.\" \"M-x p l a n RET\"
           (lambda (cx) (project-replace-plan! cx 1 (list) \"pin\" \"on-search\")))
         (define-command \"apply\" \"searching\" \"Apply.\" \"M-x a p p l y RET\"
           (lambda (cx) (project-replace-apply! cx 1 \"on-search\")))
         (define-command \"undo-all\" \"searching\" \"Undo.\" \"M-x u n d o - a RET\"
           (lambda (cx) (project-replace-undo! cx 1 \"on-search\")))"
    )
}

fn start(directory: &str) -> Server {
    common::isolated(Options {
        scheme: Some(scheme(directory)),
        ..Options::default()
    })
    .unwrap()
}

#[test]
fn a_replacement_skips_what_changed_since_the_search_and_is_undone_as_one() {
    let d = Directory::new();
    fs::create_dir(d.0.join(".git")).unwrap();
    d.file(".gitignore", "ignored.txt\n");
    let a = d.file("a.txt", "needle one\nkeep\nneedle two\n");
    d.file("b.txt", "x needle\n");
    d.file("ignored.txt", "needle ignored\n");
    let directory = d.0.display().to_string();
    let server = start(&directory);
    let mut client = TestClient::new(&server);
    client.show(&a);

    client.run("M-x g o RET");
    // Three matches in the two files that are not left out.
    client.hear("found 3 in 3 files");
    client.run("M-x p l a n RET");
    client.hear("plan 3");

    // One file changes on disk after the search, and the other in its buffer, where
    // the end is typed on, which is not a line that matched.
    fs::write(d.0.join("b.txt"), "y needle\n").unwrap();
    client.run("M-> x");
    client.run("M-x a p p l y RET");
    client.hear("applied 2 in 1 left 1");
    // The message may come before the view that shows the change.
    client.until(|c| c.text() == "pin one\nkeep\npin two\nx");
    client.run("C-x b b . t x t RET");
    client.until(|c| c.text() == "y needle\n");

    client.run("C-x b a . t x t RET");
    client.run("M-x u n d o - a RET");
    client.hear("undone 1");
    client.until(|c| c.text() == "needle one\nkeep\nneedle two\nx");
}

#[test]
fn one_undo_takes_back_the_changes_to_every_file() {
    let d = Directory::new();
    let a = d.file("a.txt", "needle one\n");
    d.file("b.txt", "x needle\n");
    let directory = d.0.display().to_string();
    let server = start(&directory);
    let mut client = TestClient::new(&server);
    client.show(&a);
    client.run("M-x g o RET");
    client.hear("found 2");
    client.run("M-x p l a n RET");
    client.hear("plan 2");
    client.run("M-x a p p l y RET");
    client.hear("applied 2 in 2 left 0");
    client.run("C-x b b . t x t RET");
    client.until(|c| c.text() == "x pin\n");

    // A change made after the replacement is in the way of undoing it.
    client.run("M-> y");
    client.run("M-x u n d o - a RET");
    client.hear("not undone");
    client.until(|c| c.text() == "x pin\ny");
    client.run("C-/");
    client.run("M-x u n d o - a RET");
    client.hear("undone 2");
    client.until(|c| c.text() == "x needle\n");
    client.run("C-x b a . t x t RET");
    client.until(|c| c.text() == "needle one\n");
}

#[test]
fn an_ended_search_says_nothing_more_and_its_number_can_be_used_again() {
    let d = Directory::new();
    let a = d.file("a.txt", "needle one\n");
    d.file("b.txt", "x needle\n");
    let directory = d.0.display().to_string();
    let server = start(&directory);
    let mut client = TestClient::new(&server);
    client.show(&a);
    client.run("M-x g o - a n d RET");
    // Nothing of the ended search reaches the command, so a search of the same
    // number afterwards counts only its own matches.
    client.run("M-x g o RET");
    client.hear("found 2 in 2 files");
    // A plan for an ended search is refused.
    client.run("M-x g o - a n d RET");
    client.run("M-x p l a n RET");
    client.hear("There is no such search");
}
