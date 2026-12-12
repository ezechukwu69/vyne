//! Several cursors at once, as the keys make them and as the commands act at them.

use crate::common;

use common::*;
use vyne_core::*;

/// A server showing a file with these contents.
fn with(contents: &str) -> Server {
    let mut s = Server::new();
    s.open(A, "/f", contents);
    s
}

#[test]
fn the_next_match_is_selected_as_well_and_typed_over_with_the_rest() {
    let text = "id = 1\nids = id\nreturn id\n";
    let mut s = with(text);
    s.run("M-n");
    // The whole word only: `ids` is another.
    assert_eq!(s.selection(), [(0, 2), (13, 15)]);
    s.run("M-n");
    assert_eq!(s.selection(), [(0, 2), (13, 15), (23, 25)]);
    s.run("M-n");
    assert_eq!(s.heard(), ["No other match"]);
    assert_eq!(s.selection().len(), 3);
    s.run("k e y");
    assert_eq!(s.text(), "key = 1\nids = key\nreturn key\n");
    s.run("C-/");
    assert_eq!(s.text(), text);
    assert_eq!(s.selection().len(), 3);
    s.run("C-g");
    assert_eq!(s.selection().len(), 1);
}

#[test]
fn matches_are_found_backward_skipped_and_taken_together() {
    let mut s = with("ab ab ab ab");
    s.run("C-e M-p M-p");
    assert_eq!(s.selection(), [(3, 5), (6, 8), (9, 11)]);
    let mut s = with("ab ab ab ab");
    s.run("M-n M-'");
    assert_eq!(s.selection(), [(0, 2), (6, 8)]);
    s.run("C-g C-x c a");
    assert_eq!(s.selection().len(), 4);
    assert_eq!(s.heard(), ["Quit"]);
    // Part of a word is found inside others.
    let mut s = with("xab abx");
    s.run("C-f C-SPC C-e M-b C-b C-x c a");
    assert_eq!(s.selection(), [(1, 3), (4, 6)]);
    let mut s = with(" ");
    s.run("M-n C-x c a");
    assert_eq!(s.heard(), ["There is no word here"; 2]);
}

#[test]
fn each_place_of_a_text_in_the_region_is_selected() {
    let mut s = with("a,b\nc,d\ne,f\n");
    s.run("C-SPC C-n C-n C-x c r , RET");
    assert_eq!(s.selection(), [(1, 2), (5, 6)]);
    s.run("C-g C-x c r , RET SPC");
    assert_eq!(s.text(), "a b\nc d\ne f\n");
}

#[test]
fn cursors_are_added_line_by_line_and_come_back_to_their_column() {
    let mut s = with("abcd\nx\nabcd\nabcd");
    s.run("C-f C-f C-f C-M-n C-M-n");
    assert_eq!(s.selection(), [(3, 3), (6, 6), (10, 10)]);
    s.run("C-g C-M-p C-M-p C-M-p");
    assert_eq!(s.heard(), ["Quit", "Beginning of buffer"]);
    assert_eq!(s.selection(), [(3, 3), (6, 6), (10, 10)]);
    s.run("M-< C-u C-M-n");
    assert_eq!(s.selection().len(), 4);
    let mut s = with("ab\ncd\nef\ngh");
    s.run("C-f C-SPC C-n C-n C-x c l");
    assert_eq!(s.selection(), [(1, 1), (4, 4), (7, 7)]);
}

/// Every command that edits or moves does so at each cursor, and undoing once takes
/// back all of it.
#[test]
fn commands_act_at_every_cursor_as_one_step() {
    let edits = [
        ("x", "xone two\nxone two\nxone two\n"),
        ("M-f DEL", "on two\non two\non two\n"),
        ("C-d", "ne two\nne two\nne two\n"),
        ("M-d", " two\n two\n two\n"),
        ("M-f M-DEL", " two\n two\n two\n"),
        ("C-k", "\n\n\n"),
        ("M-f RET", "one\ntwo\none\ntwo\none\ntwo\n"),
        ("C-e (", "one two()\none two()\none two()\n"),
        ("M-u", "ONE two\nONE two\nONE two\n"),
        ("M-f M-t", "two one\ntwo one\ntwo one\n"),
        ("C-SPC M-f C-w", " two\n two\n two\n"),
    ];
    for (keys, after) in edits {
        let mut s = with("one two\none two\none two\n");
        s.run("C-M-n C-M-n");
        let keys: Vec<&str> = keys.split(' ').collect();
        let (last, before) = keys.split_last().unwrap();
        for key in before {
            s.run(key);
        }
        assert_eq!(s.text().lines().count(), 3, "{keys:?}");
        s.run(last);
        assert_eq!(s.text(), after, "{keys:?} {:?}", s.heard());
        assert_eq!(s.selection().len(), 3, "{keys:?}");
        s.run("C-/");
        assert_eq!(s.text(), "one two\none two\none two\n", "{keys:?}");
        assert_eq!(s.selection().len(), 3, "{keys:?}");
    }
    let moves = [
        ("C-e", [7, 15, 23]),
        ("M-f", [3, 11, 19]),
        ("C-e M-b", [4, 12, 20]),
        ("C-f", [1, 9, 17]),
        ("C-n", [8, 16, 24]),
    ];
    for (keys, places) in moves {
        let mut s = with("one two\none two\none two\nlast");
        s.run("C-M-n C-M-n");
        s.run(keys);
        assert_eq!(s.selection(), places.map(|at| (at, at)), "{keys}");
    }
}

#[test]
fn each_cursor_gets_its_own_piece_back() {
    let mut s = with("one 1\ntwo 2\nsix 3\n");
    s.run("C-M-n C-M-n M-d C-e C-y");
    assert_eq!(s.text(), " 1one\n 2two\n 3six\n");
    // As a rectangle goes in at one cursor: all the pieces, a line each.
    s.run("C-g M-> C-y");
    assert_eq!(s.text(), " 1one\n 2two\n 3six\none\ntwo\nsix");
}

#[test]
fn cursors_that_meet_become_one() {
    let mut s = with("ab\ncd\n");
    s.run("C-M-n M-<");
    assert_eq!(s.selection().len(), 1);
    // Both deletions reach the start, where only one cursor is left.
    let mut s = with("a b");
    s.eval("(define-command \"two\" \"test\" \"Two.\" \"a\" (lambda (cx) (select! cx (list (list 1 1) (list 2 2)) 1)))").unwrap();
    s.run("M-x t w o RET DEL");
    assert_eq!((s.text().as_str(), s.selection()), ("b", vec![(0, 0)]));
}

#[test]
fn completion_says_it_is_for_one_cursor() {
    let mut s = with("on\non\n");
    s.run("C-M-n C-e");
    s.run("M-x c o m p l e t e RET");
    said(&mut s, "Completion works at one cursor");
}

#[test]
fn comments_and_indentation_are_changed_on_every_line_with_a_cursor() {
    let mut s = Server::new();
    s.open(A, "/f.rs", "a\nb\nc\n");
    s.run("C-M-n C-M-n C-x C-;");
    assert_eq!(s.text(), "// a\n// b\n// c\n");
    s.run("C-/");
    assert_eq!(s.text(), "a\nb\nc\n");
    s.run("C-x C-; C-x C-;");
    assert_eq!(s.text(), "a\nb\nc\n");
    let mut s = with("a\nb\n");
    s.run("C-M-n TAB");
    assert_eq!(s.text(), "    a\n    b\n");
    s.run("C-/");
    assert_eq!(s.text(), "a\nb\n");
}

#[test]
fn a_click_that_adds_puts_a_cursor_there_or_takes_it_away() {
    let mut s = with("abc\nabc\n");
    let window = s.editor.session(A).unwrap().window().id;
    let mut click = |line, column, add| {
        s.send(Event::Click {
            session: A,
            window,
            line,
            column,
            add,
        });
        s.selection()
    };
    assert_eq!(click(1, 2, true), [(0, 0), (6, 6)]);
    assert_eq!(click(0, 1, true), [(0, 0), (1, 1), (6, 6)]);
    assert_eq!(click(0, 0, true), [(1, 1), (6, 6)]);
    assert_eq!(click(1, 0, false), [(4, 4)]);
}
