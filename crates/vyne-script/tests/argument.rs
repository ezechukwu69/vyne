//! `C-u` and the numbers after it, the marks kept to go back to, and `C-l`.

use crate::common;

use common::*;
use vyne_core::*;

/// A session on a file with these contents, with nothing said yet.
fn editing(contents: &str) -> Server {
    let mut s = Server::new();
    s.open(A, "/file", contents);
    s.heard();
    s
}

fn point(s: &Server) -> usize {
    let selection = s.selection();
    assert_eq!(selection.len(), 1, "{selection:?}");
    selection[0].1
}

fn shown(s: &Server) -> Option<String> {
    let argument = s.editor.session(A).unwrap().argument();
    argument.map(|argument| argument.to_string())
}

#[test]
fn an_argument_says_how_far_a_motion_goes() {
    let mut s = editing("abcdefghijklmnopqrstuvwxyz");
    for (keys, at) in [
        ("C-u C-f", 4),
        ("C-u 2 C-f", 6),
        ("M-3 C-b", 3),
        ("C-u - C-f", 2),
        ("M-- M-2 C-b", 4),
        ("C-u C-u C-f", 20),
        ("C-u 1 2 C-b", 8),
        ("C-u 0 C-f", 8),
        ("C-u 9 9 C-f", 26),
    ] {
        s.run(keys);
        assert_eq!(point(&s), at, "{keys}");
        assert_eq!(shown(&s), None, "{keys}");
    }
    assert!(s.heard().is_empty());
    // With nowhere to go it says so.
    s.run("C-u 3 C-f");
    assert_eq!(s.heard(), ["End of buffer"]);
}

#[test]
fn the_argument_typed_so_far_is_there_to_be_shown() {
    let mut s = editing("abc");
    for (keys, so_far) in [
        ("C-u", "C-u"),
        ("C-u", "C-u C-u"),
        ("1", "C-u 1"),
        ("2", "C-u 12"),
        ("-", ""),
    ] {
        s.run(keys);
        if !so_far.is_empty() {
            assert_eq!(shown(&s).as_deref(), Some(so_far), "{keys}");
        }
    }
    // A minus sign after the digits is typed as often as they say.
    assert_eq!(s.text(), "------------abc");
}

#[test]
fn typing_is_repeated_and_undone_as_one() {
    let mut s = editing("");
    s.run("C-u 3 x C-u 2 RET");
    assert_eq!(s.text(), "xxx\n\n");
    s.run("C-/");
    assert_eq!(s.text(), "xxx");
    s.run("C-/");
    assert_eq!(s.text(), "");
    // Another C-u ends the number, so that digits type.
    s.run("C-u 3 C-u 5");
    assert_eq!(s.text(), "555");
    s.run("C-u 0 a");
    assert_eq!(s.text(), "555");
    assert!(s.heard().is_empty());
    s.run("M-- a");
    assert_eq!(s.heard(), ["Cannot insert less than nothing"]);
    assert_eq!(s.text(), "555");
}

#[test]
fn what_one_command_inserts_is_bounded() {
    let mut s = editing("");
    s.run("C-u 9 9 9 9 9 9 9 9 é");
    assert_eq!(s.heard(), ["That is too much to insert"]);
    assert_eq!(s.text(), "");
    s.run("C-u 9 9 9 9 9 9 9 9 e");
    assert_eq!(s.text().len(), 1_000_000);
}

#[test]
fn an_argument_says_how_much_is_deleted() {
    let mut s = editing("abcdefghij");
    s.run("C-u 3 C-d");
    assert_eq!(s.text(), "defghij");
    s.run("C-e C-u 2 DEL");
    assert_eq!(s.text(), "defgh");
    s.run("M-- C-d");
    assert_eq!(s.text(), "defg");
    s.run("C-a M-- DEL");
    assert_eq!(s.text(), "efg");
    assert!(s.heard().is_empty());
}

#[test]
fn lines_are_counted_and_the_column_is_kept() {
    let mut s = editing("abcd\n\nabcd\nabcd\nab");
    s.run("C-f C-f C-f C-n C-u 1 C-n");
    assert_eq!(point(&s), 9, "the column outlasts the argument");
    s.run("C-u 2 C-p");
    assert_eq!(point(&s), 3);
    s.run("C-u 3 C-e");
    assert_eq!(point(&s), 10);
    s.run("M-- C-a");
    assert_eq!(point(&s), 0, "C-a counts from the line before for -1");
    s.run("C-u 9 C-n");
    assert_eq!(point(&s), s.text().len() - 2);
    assert!(s.heard().is_empty());
}

#[test]
fn quitting_and_unbound_keys_forget_the_argument() {
    let mut s = editing("");
    s.run("C-u 5 C-g a");
    assert_eq!(s.text(), "a");
    s.run("C-u 5 C-x C-z b");
    assert_eq!(s.text(), "ab");
    // It is for one command, whether or not that makes anything of it.
    s.run("C-u 5 C-x C-s c");
    assert_eq!(s.text(), "abc");
    // Quitting a prompt forgets what was typed in it.
    s.run("M-x");
    s.run("C-u 5 C-g d");
    assert_eq!(s.text(), "abcd");
}

#[test]
fn a_command_run_by_name_is_given_the_argument() {
    let mut s = editing("abcdefgh");
    s.run("C-u 3 M-x f o r w a r d - c h a r RET");
    assert_eq!(point(&s), 3);
    // And a command of one's own can ask for it.
    s.command(
        "tell",
        "C-t",
        "(message! cx (to-string (list (prefix-argument cx) (plain-prefix-argument? cx))))",
    );
    s.heard();
    for (keys, told) in [
        ("C-t", "(#false #false)"),
        ("C-u C-t", "(4 #true)"),
        ("C-u 7 C-t", "(7 #false)"),
        ("M-- C-t", "(-1 #false)"),
    ] {
        s.run(keys);
        assert_eq!(s.heard(), [told], "{keys}");
    }
}

#[test]
fn undo_takes_as_many_changes_back_as_asked() {
    let mut s = editing("");
    s.run("RET RET RET");
    s.run("C-u 2 C-/");
    assert_eq!(s.text(), "\n");
    s.run("C-u 9 C-/");
    assert_eq!(s.text(), "");
    s.run("C-u 2 C-M-_");
    assert_eq!(s.text(), "\n\n");
    assert!(s.heard().is_empty());
}

#[test]
fn killing_counts_lines_and_words() {
    let mut s = editing("one two\nthree four\nfive\n");
    s.run("C-u 2 C-k");
    assert_eq!(s.text(), "five\n");
    // The kill before it is joined across the argument.
    s.run("C-u 1 C-k C-y");
    assert_eq!(s.text(), "one two\nthree four\nfive\n");

    let mut s = editing("one two\nthree four");
    s.run("C-n C-f C-f C-u 0 C-k");
    assert_eq!(s.text(), "one two\nree four");
    s.run("M-- C-k");
    assert_eq!(s.text(), "ree four");
    // What is killed going back goes before what was killed just now.
    s.run("C-y");
    assert_eq!(s.text(), "one two\nthree four");

    let mut s = editing("one two three four");
    s.run("M-2 M-d");
    assert_eq!(s.text(), " three four");
    s.run("C-e M-- M-d");
    assert_eq!(s.text(), " three ");
    s.run("M-2 M-DEL");
    assert_eq!(s.text(), "");
    assert!(s.heard().is_empty());
}

#[test]
fn an_argument_scrolls_by_lines() {
    let mut s = editing(&"line\n".repeat(30));
    s.send(Event::Viewport {
        session: A,
        rows: 5,
    });
    s.run("C-u 3 C-v");
    assert_eq!(s.editor.first_line(A), Some(3));
    s.run("C-u 2 M-v");
    assert_eq!(s.editor.first_line(A), Some(1));
    s.run("M-- C-v");
    assert_eq!(s.editor.first_line(A), Some(0));
    assert!(s.heard().is_empty());
}

#[test]
fn recentering_goes_round_middle_top_and_bottom() {
    let mut s = editing(&"line\n".repeat(30));
    s.send(Event::Viewport {
        session: A,
        rows: 5,
    });
    s.run("C-u 1 0 C-n");
    for first in [8, 10, 6, 8, 10] {
        s.run("C-l");
        assert_eq!(s.editor.first_line(A), Some(first));
    }
    // Another command starts the round again.
    s.run("C-f C-l");
    assert_eq!(s.editor.first_line(A), Some(8));
    for (keys, first) in [
        ("C-u 1 C-l", 9),
        ("M-- C-l", 6),
        ("C-u C-l", 8),
        ("C-u 0 C-l", 10),
        ("C-u 9 9 C-l", 6),
        ("C-u - 9 9 C-l", 10),
    ] {
        s.run(keys);
        assert_eq!(s.editor.first_line(A), Some(first), "{keys}");
    }
    assert_eq!(point(&s), 51, "the cursor stays");
    assert!(s.heard().is_empty());
}

#[test]
fn marks_are_kept_and_gone_back_to_in_turn() {
    let mut s = editing("abcdefghijkl");
    s.run("C-u C-SPC");
    assert_eq!(s.heard(), ["No mark is set in this buffer"]);
    s.run("C-SPC C-u 5 C-f C-SPC C-u 4 C-f C-SPC C-e");
    for at in [9, 5, 0, 9, 5] {
        s.run("C-u C-SPC");
        assert_eq!(point(&s), at);
    }
    // Going back ends selecting, and the marks move with the text.
    s.run("C-a x x");
    // Text put in at a mark goes after it.
    for at in [0, 11, 7] {
        s.run("C-u C-SPC");
        assert_eq!(point(&s), at);
        assert_eq!(s.selection(), [(at, at)]);
    }
    assert!(s.heard().is_empty());
}

#[test]
fn leaping_to_an_end_and_ending_a_search_keep_the_mark_there_was() {
    let mut s = editing("abc needle def");
    s.run("C-f C-f M-> M-<");
    for at in [14, 2, 14] {
        s.run("C-u C-SPC");
        assert_eq!(point(&s), at);
    }
    let mut s = editing("abc needle def");
    s.run("C-f C-SPC");
    s.run("C-g C-f C-s d l e RET");
    let found = point(&s);
    assert_eq!(found, 10);
    s.run("C-u C-SPC");
    assert_eq!(point(&s), 2, "where the search began");
    s.run("C-u C-SPC");
    assert_eq!(point(&s), 1, "and the mark from before it");
}

#[test]
fn leaping_while_selecting_leaves_the_mark() {
    let mut s = editing("abcdef");
    s.run("C-SPC");
    s.run("C-f C-f M->");
    assert_eq!(s.selection(), [(0, 6)]);
    s.run("C-x C-x");
    assert_eq!(point(&s), 0);
}

#[test]
fn only_so_many_marks_are_kept() {
    let mut s = editing(&"x".repeat(40));
    for _ in 0..25 {
        // C-g would interrupt a command still running.
        s.run("C-SPC");
        s.run("C-g C-f");
    }
    let mut seen = Vec::new();
    for _ in 0..MARKS + 3 {
        s.run("C-u C-SPC");
        seen.push(point(&s));
    }
    let newest: Vec<usize> = (24 - MARKS..25).rev().collect();
    assert_eq!(seen[..=MARKS], newest[..]);
    assert_eq!(seen[MARKS + 1..], newest[..2]);
}

#[test]
fn each_session_keeps_its_own_marks_which_follow_the_other() {
    let mut s = editing("abcdefgh");
    s.open(B, "/file", "");
    s.run("C-u 4 C-f C-SPC");
    s.run("C-g C-u 2 C-f C-SPC");
    s.run("C-g");
    s.press(B, "x x");
    assert_eq!(s.heard(), ["Quit", "Quit"]);
    s.press(B, "C-u C-SPC");
    s.settle();
    assert_eq!(s.heard(), ["No mark is set in this buffer"]);
    s.run("C-u C-SPC");
    assert_eq!(point(&s), 8);
    s.run("C-u C-SPC");
    assert_eq!(point(&s), 6);
    // A session that leaves takes its marks with it.
    s.send(Event::SessionEnded { session: A });
    s.press(B, "y");
    s.settle();
}
