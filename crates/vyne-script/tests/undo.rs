//! Going through the states a text has been in, those typed over after an undo too.

use crate::common;

use common::*;

fn rows(s: &Server) -> Vec<String> {
    let surface = s.editor.surfaces().by_name("*undo history*").unwrap();
    let rows = surface.shown("table", "undo history").into_iter();
    rows.map(|row| {
        // All but when it was made.
        let (first, cells) = (&row.row.text, &row.row.cells);
        format!("{first}|{}|{}", cells[1], cells[2])
    })
    .collect()
}

#[test]
fn lost_text_is_stepped_back_to_and_on_from() {
    let mut s = Server::new();
    s.open(A, "/f", "");
    s.run("o n e C-SPC C-/");
    s.run("t w o");
    s.heard();
    assert_eq!(s.text(), "two");
    s.run("M-_");
    assert_eq!(s.heard(), ["State 2 of 3"]);
    assert_eq!(s.text(), "one");
    s.run("M-_ M-_");
    assert_eq!(s.text(), "");
    assert_eq!(s.heard(), ["State 1 of 3", "No earlier state of the text"]);
    s.run("C-u 9 M-+");
    assert_eq!(s.text(), "two");
    s.run("M-+");
    assert_eq!(s.heard(), ["State 3 of 3", "No later state of the text"]);
}

#[test]
fn the_history_lists_the_states_shows_one_and_takes_it() {
    let mut s = Server::new();
    s.open(A, "/f", "start\n");
    s.run("o n e C-/");
    s.run("t w o C-x U");
    assert_eq!(
        rows(&s),
        [
            "●|now|+ two",
            " |other branch|+ one",
            " |undo 1 · saved|the text as it was",
        ]
    );
    let pane = |s: &Server| {
        let surface = s.editor.surfaces().by_name("*undo history*").unwrap();
        format!("{:?}", surface.tree)
    };
    assert!(pane(&s).contains("− start"), "{}", pane(&s));
    assert!(pane(&s).contains("+ twostart"), "{}", pane(&s));
    s.run("<down>");
    assert!(pane(&s).contains("+ onestart"), "{}", pane(&s));
    // Leaving changes nothing; RET takes the state at the cursor.
    s.run("q");
    assert_eq!(s.text(), "twostart\n");
    s.heard();
    s.run("C-x U <down> RET");
    assert_eq!(s.text(), "onestart\n");
    assert_eq!(s.heard(), ["State 2 of 3"]);
}

#[test]
fn the_history_tells_changes_in_several_places_apart_and_moves_by_letters() {
    let mut s = Server::new();
    s.open(A, "/f", "ab cd ab\n");
    s.run("M-n M-n x y C-x U");
    assert_eq!(
        rows(&s),
        [
            "●|now|− ab ab  + xy xy",
            " |undo 1 · saved|the text as it was"
        ]
    );
    s.run("j n k p j RET");
    assert_eq!(s.text(), "ab cd ab\n");
}
