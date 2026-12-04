//! `M-%` and `C-M-%`: stepping through matches with a key's answer for each.

use crate::common;

use common::*;

/// A server with a file of this text, asked to replace `from` with `to` by `keys`.
fn asked(text: &str, keys: &str, from: &str, to: &str) -> Server {
    let mut s = Server::new();
    s.open(A, "/d/f", text);
    s.run(keys);
    s.enter(A, from);
    s.run("RET");
    s.enter(A, to);
    s.run("RET");
    s
}

fn plain(text: &str) -> Server {
    asked(text, "M-%", "a", "b")
}

#[test]
fn y_n_and_bang_replace_one_leave_one_and_replace_the_rest() {
    let mut s = plain("a a a a");
    s.run("y n !");
    assert_eq!(s.text(), "b a b b");
    assert_eq!(s.heard().last().unwrap(), "Replaced 3 occurrences");
}

#[test]
fn q_stops_with_what_was_answered_and_space_and_del_are_y_and_n() {
    let mut s = plain("a a a a");
    s.run("SPC DEL SPC q");
    assert_eq!(s.text(), "b a b a");
    assert_eq!(s.heard().last().unwrap(), "Replaced 2 occurrences");
    let mut s = plain("a a");
    s.run("y q");
    assert_eq!(s.heard().last().unwrap(), "Replaced 1 occurrence");
}

#[test]
fn a_dot_replaces_this_one_and_stops() {
    let mut s = plain("a a a");
    s.run("n .");
    assert_eq!(s.text(), "a b a");
}

#[test]
fn caret_goes_back_to_the_match_before_and_u_takes_back_a_replacement() {
    let mut s = plain("a a a a");
    s.run("y ^ n y q");
    assert_eq!(s.text(), "a b a a");
    let mut s = plain("a a a a");
    s.run("y y n u q");
    assert_eq!(s.text(), "b a a a");
}

#[test]
fn the_end_with_no_more_matches_replaces_what_was_answered() {
    let mut s = plain("a a");
    s.run("y y");
    assert_eq!(s.text(), "b b");
    assert_eq!(s.heard().last().unwrap(), "Replaced 2 occurrences");
}

#[test]
fn a_regexp_replacement_names_its_groups() {
    let mut s = asked("k=v x=y", "C-M-%", "([a-z])=([a-z])", "\\2=\\1<\\&>");
    s.run("!");
    assert_eq!(s.text(), "v=k<k=v> y=x<x=y>");
}

#[test]
fn text_is_not_a_pattern_unless_it_is_asked_to_be() {
    let mut s = asked("a.c abc", "M-%", "a.c", "X");
    s.run("!");
    assert_eq!(s.text(), "X abc");
}

#[test]
fn only_the_region_is_replaced_and_the_whole_run_is_one_undo_step() {
    let mut s = Server::new();
    s.open(A, "/d/f", "a a a a");
    s.run("C-SPC C-f C-f C-f");
    s.run("M-%");
    s.enter(A, "a");
    s.run("RET");
    s.enter(A, "b");
    s.run("RET");
    s.run("!");
    assert_eq!(s.text(), "b b a a");
    s.run("C-/");
    assert_eq!(s.text(), "a a a a");
}
