//! The mark, killing and yanking, as the keys run them.

use crate::common;

use common::*;

/// A server showing a file with these contents.
fn with(contents: &str) -> Server {
    let mut s = Server::new();
    s.open(A, "/f", contents);
    s
}

fn cursor(s: &Server) -> usize {
    s.selection()[0].1
}

#[test]
fn killing_lines_one_after_another_keeps_them_as_one() {
    let mut s = with("one\ntwo\nthree\n");
    s.run("C-k");
    assert_eq!(s.text(), "\ntwo\nthree\n");
    s.run("C-k C-k C-k");
    assert_eq!(s.text(), "three\n");
    s.run("C-y");
    assert_eq!(s.text(), "one\ntwo\nthree\n");
    assert_eq!(cursor(&s), 8);
    assert_eq!(s.heard(), Vec::<String>::new());
    s.run("C-/");
    assert_eq!(s.text(), "three\n");
}

#[test]
fn blanks_before_the_line_break_go_with_it() {
    let mut s = with("ab  \t\ncd");
    s.run("C-f C-f C-k");
    assert_eq!(s.text(), "abcd");
    s.run("C-k C-k");
    assert_eq!(s.text(), "ab");
    assert_eq!(s.heard(), ["End of buffer"]);
}

#[test]
fn anything_between_two_kills_keeps_them_apart() {
    for between in ["C-f", "C-x z", "M-x C-g"] {
        let mut s = with("one\ntwo\n");
        s.run("C-k");
        // One at a time, as C-g would otherwise give up on a command still running.
        for key in between.split(' ') {
            s.run(key);
        }
        // The second kill, joined, would bring both back.
        s.run("C-k C-y");
        assert_eq!(s.text(), "\ntwo\n", "{between}");
    }
}

#[test]
fn words_are_killed_either_way_and_joined_in_order() {
    let mut s = with("one two three four");
    s.run("M-f M-f M-d");
    assert_eq!(s.text(), "one two four");
    s.run("M-d");
    assert_eq!(s.text(), "one two");
    s.run("M-DEL M-DEL");
    assert_eq!(s.text(), "");
    // Backward kills go before what was killed, forward ones after.
    s.run("C-y");
    assert_eq!(s.text(), "one two three four");
    s.run("M-d");
    assert_eq!(s.heard(), ["End of buffer"]);
    s.run("M-< M-DEL");
    assert_eq!(s.heard(), ["Beginning of buffer"]);
}

#[test]
fn the_region_runs_from_the_mark_to_the_cursor() {
    let mut s = with("one two three");
    s.run("C-SPC M-f");
    assert_eq!(s.selection(), [(0, 3)]);
    s.run("C-w");
    assert_eq!(s.text(), " two three");
    s.run("M-> C-y");
    assert_eq!(s.text(), " two threeone");
    // Selecting ended with the change.
    s.run("C-b");
    assert_eq!(s.selection(), [(12, 12)]);
}

#[test]
fn the_mark_still_makes_a_region_after_selecting_has_ended() {
    let mut s = with("one two");
    s.run("C-SPC");
    s.run("C-g");
    s.run("M-f C-w");
    assert_eq!(s.text(), " two");
    assert_eq!(s.heard(), ["Quit"]);
}

#[test]
fn marking_again_in_the_same_place_stops_selecting() {
    let mut s = with("abc");
    s.run("C-SPC C-SPC C-f");
    assert_eq!(s.selection(), [(1, 1)]);
    s.run("C-SPC C-f C-SPC C-f");
    assert_eq!(s.selection(), [(2, 3)]);
}

#[test]
fn a_region_needs_a_mark() {
    for keys in ["C-w", "M-w"] {
        let mut s = with("abc");
        s.eval("(set-setting! 'kill-region-dwim #f)").unwrap();
        s.run(keys);
        assert_eq!(s.heard(), ["The mark is not set, so there is no region"]);
        assert_eq!(s.text(), "abc");
    }
    let mut s = with("abc");
    s.run("C-x C-x");
    assert_eq!(s.heard(), ["No mark is set in this buffer"]);
}

#[test]
fn a_copy_leaves_the_text_and_stops_selecting() {
    let mut s = with("one two");
    s.run("C-SPC M-f M-w");
    assert_eq!(s.text(), "one two");
    assert_eq!(s.selection(), [(3, 3)]);
    s.run("M-> C-y");
    assert_eq!(s.text(), "one twoone");
    // A copy is not added to by the kill after it.
    s.run("M-< M-w C-k C-y");
    assert_eq!(s.text(), "one twoone");
}

#[test]
fn the_mark_and_the_cursor_change_places() {
    let mut s = with("one two");
    s.run("M-f C-SPC M-f");
    s.run("C-x C-x");
    assert_eq!(s.selection(), [(7, 3)]);
    s.run("C-x C-x");
    assert_eq!(s.selection(), [(3, 7)]);
    s.run("C-x h");
    assert_eq!(s.selection(), [(7, 0)]);
    s.run("C-w");
    assert_eq!(s.text(), "");
}

#[test]
fn yanking_again_goes_back_through_the_kills_and_round() {
    let mut s = with("a b c");
    s.run("M-d C-f M-d C-f M-d");
    assert_eq!(s.text(), "  ");
    s.run("C-y");
    let end = s.text();
    assert_eq!(end, "  c");
    s.run("M-y");
    assert_eq!(s.text(), "  b");
    s.run("M-y");
    assert_eq!(s.text(), "  a");
    s.run("M-y");
    assert_eq!(s.text(), "  c");
    assert_eq!(cursor(&s), 3);
    assert_eq!(s.heard(), Vec::<String>::new());
    // After anything else, M-y asks which kill to insert.
    s.run("C-b M-y");
    assert_eq!(s.heard(), Vec::<String>::new());
    assert_eq!(s.text(), "  c");
}

#[test]
fn a_kill_is_chosen_from_all_of_them_and_yanking_goes_on_from_it() {
    let mut s = with("a b c");
    s.run("M-d C-f M-d C-f M-d");
    // M-y after a kill asks, the latest first.
    s.run("M-y");
    assert_eq!(s.text(), "  ");
    s.run("C-n RET");
    assert_eq!(s.text(), "  b");
    s.run("M-y");
    assert_eq!(s.text(), "  a");
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn yanking_again_never_replaces_what_someone_else_typed() {
    let mut s = Server::new();
    s.enter(A, "ab");
    s.run("M-< C-k C-y");
    // The other session types inside what was yanked.
    s.press(B, "C-f");
    s.enter(B, "!");
    s.run("M-y");
    assert_eq!(s.heard(), ["The yanked text has changed"]);
    assert_eq!(s.text(), "a!b");
}

#[test]
fn an_empty_ring_has_nothing_to_yank() {
    let mut s = with("abc");
    s.run("C-y");
    assert_eq!(s.heard(), ["The kill ring is empty"]);
    s.run("M-y");
    assert_eq!(s.heard(), ["The kill ring is empty"]);
}

/// Binds `C-t` to put cursors at these positions.
fn cursors(s: &mut Server, at: &[usize]) {
    let ranges: Vec<String> = at.iter().map(|at| format!("(list {at} {at})")).collect();
    let body = format!("(select! cx (list {}) 0)", ranges.join(" "));
    s.command("cursors", "C-t", &body);
    s.run("C-t");
}

#[test]
fn each_cursor_keeps_and_gets_back_its_own_piece() {
    let mut s = with("ab\ncd\n");
    cursors(&mut s, &[0, 3]);
    s.run("C-k");
    assert_eq!(s.text(), "\n\n");
    s.run("C-y");
    assert_eq!(s.text(), "ab\ncd\n");
    assert_eq!(s.selection(), [(2, 2), (5, 5)]);
    // One cursor gets both, a line apiece.
    s.run("M-> C-y");
    assert_eq!(s.text(), "ab\ncd\nab\ncd");
    s.run("M-y");
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn only_one_cursor_goes_back_through_the_kills() {
    let mut s = with("ab\ncd\n");
    cursors(&mut s, &[0, 3]);
    s.run("C-k C-y M-y");
    assert_eq!(s.heard(), ["Only one cursor can go through the kills"]);
    assert_eq!(s.text(), "ab\ncd\n");
}

#[test]
fn kills_that_overlap_are_made_once() {
    let mut s = with("abcdef");
    cursors(&mut s, &[1, 3]);
    s.run("C-k");
    assert_eq!(s.text(), "a");
    assert_eq!(s.heard(), Vec::<String>::new());
    s.run("M-> C-y");
    assert_eq!(s.text(), "abcdef");
}

#[test]
fn positions_are_counted_in_bytes() {
    let mut s = with("h\u{e9}llo w\u{f6}rld\n");
    s.run("M-d");
    assert_eq!(s.text(), " w\u{f6}rld\n");
    s.run("M-> C-y");
    assert_eq!(s.text(), " w\u{f6}rld\nh\u{e9}llo");
    assert_eq!(cursor(&s), s.text().len());
    s.run("M-y");
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn line_breaks_go_into_each_buffer_as_it_keeps_them() {
    // A file with both kinds keeps them in its text.
    let mut s = with("a\r\nb\n");
    s.run("C-k C-k C-y");
    assert_eq!(s.text(), "a\r\nb\n");
    // Elsewhere they are the buffer's own.
    s.run("C-x b");
    s.enter(A, "*scratch*");
    s.run("RET C-y");
    assert_eq!(s.text(), "a\n");
}

#[test]
fn a_buffer_that_cannot_be_changed_can_be_copied_from() {
    let mut s = Server::new();
    // Something for the messages buffer to hold.
    s.run("C-x z");
    s.run("C-h e M-<");
    s.heard();
    let said = s.text();
    s.run("C-k");
    let heard = s.heard();
    assert!(heard[0].contains("did nothing"), "{heard:?}");
    // Nothing but the refusal itself was added.
    let added = s.text().split_off(said.len());
    assert_eq!(added, format!("{}\n", heard[0]));
    // What the refused command would have removed was not kept.
    s.run("C-y");
    assert_eq!(s.heard(), ["The kill ring is empty"]);
    s.run("C-SPC C-f M-w C-x b");
    s.enter(A, "*scratch*");
    s.run("RET C-y");
    assert_eq!(s.text(), said[..1]);
}

#[test]
fn a_kill_can_be_yanked_into_a_prompt() {
    let mut s = with("scratch");
    s.run("C-k C-x b C-y");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    assert_eq!(prompt.input(), "scratch");
    s.run("RET");
    assert_eq!(s.text(), "");
}

#[test]
fn each_session_has_its_own_kills() {
    let mut s = with("abc");
    s.run("C-k");
    s.press(B, "C-y");
    s.settle();
    let said = std::mem::take(&mut s.said);
    assert_eq!(said, [(B, "The kill ring is empty".to_owned())]);
}

#[test]
fn killing_leaves_nothing_selected() {
    for kill in ["C-k", "M-d"] {
        let mut s = with("hello world");
        s.run("C-SPC C-f C-f");
        s.run(kill);
        assert_eq!(s.selection(), [(2, 2)], "{kill}");
        s.run("x");
        assert!(s.text().starts_with("hex"), "{kill}: {}", s.text());
    }
    let mut s = with("one two");
    s.run("C-SPC M-f M-DEL");
    assert_eq!(s.selection(), [(0, 0)]);
}

#[test]
fn cursors_stay_by_their_text_when_others_remove_text_before_them() {
    let mut s = with("ab cd\nef gh\n");
    cursors(&mut s, &[0, 6]);
    s.run("M-d");
    assert_eq!(s.text(), " cd\n gh\n");
    assert_eq!(s.selection(), [(0, 0), (4, 4)]);
}

/// As in Emacs, a region goes before the kill made just now if the cursor is before
/// the mark, and after it otherwise.
#[test]
fn where_the_cursor_is_says_which_end_of_a_kill_a_region_joins() {
    // The mark is at the end.
    let mut s = with("one two");
    s.run("M-> C-SPC M-<");
    s.run("C-g");
    s.run("M-d C-w C-y");
    assert_eq!(s.text(), " twoone");
    // The mark is at the start.
    let mut s = with("one two");
    s.run("C-SPC M-f");
    s.run("C-g");
    s.run("C-k C-w C-y");
    assert_eq!(s.text(), " twoone");
    // The same with the region still selected.
    let mut s = with("one two");
    s.run("M-> C-SPC M-b");
    s.run("C-w C-y");
    assert_eq!(s.text(), "one two");
}

#[test]
fn yanking_into_a_prompt_keeps_it_one_line() {
    let mut s = with("a\nb\n");
    s.run("C-x h C-w");
    s.run("C-x b C-y");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    assert_eq!(prompt.input(), "a b ");
    s.run("M-y");
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn quitting_keeps_the_mark_of_the_cursor_it_keeps() {
    let mut s = with("ab\ncd\nef\n");
    s.command("two", "C-t", "(select! cx (list (list 0 0) (list 6 6)) 1)");
    s.run("C-t C-SPC C-f");
    s.run("C-g");
    assert_eq!(s.selection(), [(7, 7)]);
    s.run("C-w");
    assert_eq!(s.text(), "ab\ncd\nf\n");
}

#[test]
fn a_script_cannot_ask_for_a_join_there_is_not() {
    let mut s = with("abc");
    s.command("wrong", "C-t", "(kill! cx (list \"x\") \"sideways\")");
    s.run("C-t");
    let heard = s.heard();
    assert!(heard[0].contains("not sideways"), "{heard:?}");
}

#[test]
fn killing_with_no_region_takes_the_word_before_each_cursor() {
    let mut s = with("one two\nthree four");
    s.run("M-f M-f C-w");
    assert_eq!(s.text(), "one \nthree four");
    s.run("C-y");
    assert_eq!(s.text(), "one two\nthree four");
    // With a region, it is the region that goes.
    s.run("C-SPC M-b C-w");
    assert_eq!(s.text(), "one \nthree four");
}

#[test]
fn duplicate_lines_go_from_the_region_or_the_buffer_keeping_the_first() {
    let mut s = with("b\na\nb\n\nc\na\n\nd\n");
    s.run("M-x d e l e t e - d u p l i c a t e - l i n e s RET");
    assert_eq!(s.text(), "b\na\n\nc\nd\n");
    let mut s = with("x\nx\ny\ny\nz\nz\n");
    s.run("C-n C-SPC C-n C-n C-n M-x d e l e t e - d u p l i c a t e - l i n e s RET");
    assert_eq!(s.text(), "x\nx\ny\nz\nz\n");
    s.run("C-/");
    assert_eq!(s.text(), "x\nx\ny\ny\nz\nz\n");
}

#[test]
fn a_paragraph_goes_a_sentence_to_a_line_and_back_to_one_line() {
    let mut s = with("One two. Three\nfour! Five?\n\nSix.\n");
    s.run("M-x f i l l - p a r a g r a p h - s e n t e n c e s RET");
    assert_eq!(s.text(), "One two.\nThree four!\nFive?\n\nSix.\n");
    s.run("M-x u n f i l l - p a r a g r a p h RET");
    assert_eq!(s.text(), "One two. Three four! Five?\n\nSix.\n");
}
