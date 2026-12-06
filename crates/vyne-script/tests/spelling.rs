//! Spelling: misspellings marked on a pause, moved between and mended.

use crate::common;

use common::*;
use vyne_core::*;

/// A text file with its text, a key pressed and a pause that follows it, and what the
/// pause came to.
fn paused(text: &str) -> Server {
    let mut s = Server::new();
    s.open(A, "/notes.txt", text);
    s.press(A, "C-a");
    s.send(Event::Paused);
    s.next_report();
    s
}

fn marked(s: &Server) -> Vec<(usize, usize, String)> {
    let buffer = s.editor.session(A).unwrap().window().buffer;
    s.editor
        .decorations(buffer)
        .iter()
        .filter_map(|one| match one.kind {
            decorate::Kind::Range { start, end } => Some((start, end, one.face.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_pause_marks_the_misspelled_words_in_sight() {
    let s = paused("cats running, a quik fox\nand wrngx\n");
    let face = |at: &(usize, usize, String)| at.2 == "misspelling";
    let found = marked(&s);
    assert!(found.iter().all(face), "{found:?}");
    let text = s.text();
    let mut words: Vec<&str> = found.iter().map(|at| &text[at.0..at.1]).collect();
    words.sort_unstable();
    assert_eq!(words, ["quik", "wrngx"]);
}

#[test]
fn words_are_checked_in_the_comments_of_code_and_not_beside_them() {
    let mut s = Server::new();
    s.open(A, "/a.rs", "fn quikfn() {} // a spleling\nlet strng = 1;\n");
    s.eval("(set-setting-for! (list 'mode 'rust-mode) 'spell-check #t)")
        .unwrap();
    s.press(A, "C-a");
    s.send(Event::Paused);
    s.next_report();
    let text = s.text();
    let words: Vec<&str> = marked(&s).iter().map(|at| &text[at.0..at.1]).collect();
    assert_eq!(words, ["spleling"]);
}

#[test]
fn next_and_previous_go_round() {
    let mut s = paused("good qwrty here wrngx\n");
    s.run("M-g w");
    assert_eq!(s.selection(), [(5, 5)]);
    s.run("M-g w");
    assert_eq!(s.selection(), [(16, 16)]);
    s.run("M-g w");
    assert_eq!(s.selection(), [(5, 5)]);
    s.run("M-g W");
    assert_eq!(s.selection(), [(16, 16)]);
}

#[test]
fn correcting_puts_a_suggestion_in_place_of_the_word() {
    let mut s = paused("a quik fox\n");
    s.run("M-g w");
    s.run("M-$");
    s.press(A, "q u i c k RET");
    s.settle();
    assert_eq!(s.text(), "a quick fox\n");
}

#[test]
fn a_word_added_or_ignored_is_marked_no_more() {
    let mut s = paused("zorblat zyxqwu\n");
    assert_eq!(marked(&s).len(), 2);
    s.run("M-x s p e l l - i g n o r e - w o r d RET");
    assert_eq!(marked(&s).len(), 1);
    s.run("M-g w");
    s.run("M-x s p e l l - a d d - w o r d RET");
    assert!(marked(&s).is_empty());
    let kept = std::fs::read_to_string(state_directory().unwrap().join("personal-dictionary.txt"));
    assert!(kept.unwrap().lines().any(|word| word == "zyxqwu"));
}

#[test]
fn turning_it_off_takes_the_marks_back_and_typing_waits_for_nothing() {
    let mut s = paused("qwrty\n");
    assert_eq!(marked(&s).len(), 1);
    s.run("M-x t o g g l e - s p e l l - c h e c k RET");
    assert!(marked(&s).is_empty());
    assert!(!s.waiting(A));
}
