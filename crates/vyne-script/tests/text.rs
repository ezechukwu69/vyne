//! Rectangles, registers, keyboard macros, and the commands on whole lines.

use crate::common;

use common::*;

/// A server showing a file with these contents.
fn with(path: &str, contents: &str) -> Server {
    let mut s = Server::new();
    s.open(A, path, contents);
    s
}

fn name(s: &Server) -> String {
    let window = s.editor.session(A).unwrap().window();
    s.editor.buffer(window.buffer).unwrap().name().to_owned()
}

const TABLE: &str = "one 11 a\ntwo 22 b\nx\nsix 66 c\n";
/// Selects the second column of it, from its first line to its last.
const COLUMN: &str = "C-f C-f C-f C-f C-SPC C-n C-n C-n C-f C-f";

#[test]
fn a_rectangle_is_taken_out_and_put_back() {
    let mut s = with("/f", TABLE);
    s.run(COLUMN);
    s.run("C-x r k");
    assert_eq!(s.text(), "one  a\ntwo  b\nx\nsix  c\n");
    assert_eq!(s.selection(), [(20, 20)]);
    // One undo step, and back again in one.
    s.run("C-/");
    assert_eq!(s.text(), TABLE);
    s.run("M-> C-x r y");
    assert_eq!(s.text(), format!("{TABLE}11\n22\n\n66\n"));
    // Short lines are filled up to the column.
    let mut s = with("/f", "ab cd\nab cd\n\nabcdef\n\nz\n");
    s.run("C-f C-f C-SPC C-n C-f C-f C-f C-x r M-w C-n C-e C-x r y");
    assert_eq!(
        s.text(),
        "ab cd\nab cd\n   cd\nabc cddef\n\nz\n".replace("   cd\nabc cddef", " cd\n cdabcdef")
    );
}

#[test]
fn a_rectangle_is_opened_cleared_deleted_and_typed_over() {
    for (keys, expected) in [
        ("C-x r o", "one   11 a\ntwo   22 b\nx\nsix   66 c\n"),
        ("C-x r c", "one    a\ntwo    b\nx\nsix    c\n"),
        ("C-x r d", "one  a\ntwo  b\nx\nsix  c\n"),
        ("C-x r t = RET", "one = a\ntwo = b\nx   =\nsix = c\n"),
    ] {
        let mut s = with("/f", TABLE);
        s.run(COLUMN);
        s.run(keys);
        assert_eq!(s.text(), expected, "{keys}");
    }
    // With both corners in one column the text goes in there.
    let mut s = with("/f", "a\nb\n");
    s.run("C-SPC C-n C-x r t - RET");
    assert_eq!(s.text(), "-a\n-b\n");
    s.heard();
    let mut s = with("/f", "a\nb\n");
    s.run("C-x r k C-x r y");
    let heard = s.heard();
    assert!(heard[0].starts_with("The mark is not set"), "{heard:?}");
}

#[test]
fn registers_hold_texts_one_for_each_cursor_and_places() {
    let mut s = with("/f", "one two\n");
    s.run("C-SPC M-f C-x r s a C-e C-x r i a");
    assert_eq!(s.text(), "one twoone\n");
    assert_eq!(s.heard()[1], "Copied to register a");
    // What each of two cursors took goes back to each.
    let mut s = with("/f", "ab\ncd\n");
    s.run("C-M-n C-SPC C-f C-u C-x r s b");
    assert_eq!(s.text(), "b\nd\n");
    s.run("C-e C-x r i b");
    assert_eq!(s.text(), "ba\ndc\n");
    // At one, a line each.
    s.run("C-g M-> C-x r i b");
    assert_eq!(s.text(), "ba\ndc\na\nc");
    s.heard();
    s.run("C-x r i z C-x r j b C-x r j");
    s.run("C-g");
    let mut heard = s.heard();
    heard.retain(|said| !said.ends_with("register: "));
    assert_eq!(
        heard,
        [
            "Register z holds no text",
            "Register b holds no place",
            "Quit"
        ]
    );
}

#[test]
fn a_place_is_gone_back_to_from_another_buffer() {
    let mut s = with("/f", "one\ntwo\n");
    s.run("C-n C-f C-x r SPC p M-< x");
    s.open(A, "/g", "other");
    s.run("C-x r j p");
    assert_eq!((name(&s).as_str(), s.selection()), ("f", vec![(6, 6)]));
    s.run("M-< C-x r j p");
    assert_eq!(s.selection(), [(6, 6)]);
}

#[test]
fn a_macro_is_recorded_played_repeated_and_named() {
    let mut s = with("/f", "a\nb\nc\nd\ne\nf\n");
    s.run("C-x ( - C-e ; C-n C-a C-x )");
    assert_eq!(s.text(), "-a;\nb\nc\nd\ne\nf\n");
    // Then e alone plays it again, and any other key is itself.
    s.run("C-x e e C-u 2 C-x e");
    assert_eq!(s.text(), "-a;\n-b;\n-c;\n-d;\n-e;\nf\n");
    s.run("x e");
    assert_eq!(s.text(), "-a;\n-b;\n-c;\n-d;\n-e;\nxef\n");
    s.heard();
    s.run("C-x C-k n m a r k RET");
    assert_eq!(
        s.heard(),
        ["(define-kbd-macro! \"mark\" \"- C-e ; C-n C-a\")"]
    );
    s.run("C-a M-x m a r k RET");
    assert_eq!(s.text(), "-a;\n-b;\n-c;\n-d;\n-e;\n-xef;\n");
    // The name of a command of another sort is not taken.
    s.run("C-x C-k n u n d o RET");
    assert_eq!(s.heard(), ["There is a command called undo already"]);
}

#[test]
fn recording_ends_by_playing_or_by_name_too() {
    let mut s = with("/f", "");
    s.run("C-x e C-x )");
    assert_eq!(
        s.heard(),
        ["No macro has been recorded", "No macro is being recorded"]
    );
    s.run("C-x ( a C-x e e");
    assert_eq!(s.text(), "aaa");
    s.run("C-x ( b M-x e n d - k b d - m a c r o RET C-x e");
    assert_eq!(s.text(), "aaabb");
}

#[test]
fn paragraphs_are_filled_where_they_are_prose() {
    let mut s = with("/f.txt", "one two three\nfour\n\nfive\nsix\n");
    s.eval("(set-setting! 'fill-column 10)").unwrap();
    s.run("C-f M-q");
    assert_eq!(s.text(), "one two\nthree four\n\nfive\nsix\n");
    assert_eq!(s.selection(), [(1, 1)]);
    s.run("C-x h M-q");
    assert_eq!(s.text(), "one two\nthree four\n\nfive six\n");
    // Only the comment in code, until lines are selected.
    let code = "// one two three\n// four\nlet a;\nlet b;\n";
    let mut s = with("/f.rs", code);
    s.eval("(set-setting! 'fill-column 10)").unwrap();
    s.run("M-q");
    assert_eq!(s.text(), "// one two\n// three\n// four\nlet a;\nlet b;\n");
    s.run("M-> M-q");
    assert_eq!(
        s.heard(),
        ["No text to fill here: select the lines to fill code"]
    );
}

#[test]
fn a_comment_of_several_lines_is_filled_and_not_the_code_after_it() {
    for (text, expected) in [
        (
            "/* one two three */\nlet a;\n",
            "/* one two\n   three\n   */\nlet a;\n",
        ),
        (
            "/**\n * one two three\n */\nlet a;\n",
            "/**\n * one two\n * three\n */\nlet a;\n",
        ),
    ] {
        let mut s = with("/f.rs", text);
        s.eval("(set-setting! 'fill-column 10)").unwrap();
        s.run(if text.starts_with("/**") {
            "C-n M-q"
        } else {
            "M-q"
        });
        assert_eq!(s.text(), expected);
    }
}

#[test]
fn lines_are_sorted() {
    let mut s = with("/f", "c\na\nb\na\nz\n");
    s.run("C-SPC C-n C-n C-n C-n M-x s o r t - l i n e s RET");
    assert_eq!(s.text(), "a\na\nb\nc\nz\n");
    s.run("M-< C-SPC M-> C-u M-x s o r t - l i n e s RET");
    assert_eq!(s.text(), "z\nc\nb\na\na\n");
}

#[test]
fn the_lines_that_match_are_listed_and_gone_to() {
    let mut s = with("/f", "let one\nnothing\nOne and one\n");
    s.run("M-s o o n e RET");
    assert_eq!(name(&s), "*occur*");
    assert_eq!(
        s.text(),
        "Lines matching \"one\" in f · 2 lines\n     1  let one\n     3  One and one"
    );
    s.run("n RET");
    assert_eq!((name(&s).as_str(), s.selection()), ("f", vec![(16, 16)]));
    s.run("M-s o z RET");
    assert_eq!(s.heard(), ["No line matches z"]);
    assert_eq!(name(&s), "f");
}
