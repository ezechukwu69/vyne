//! Transposing characters and words and changing case, as the keys run them.

use crate::common;

use common::*;

/// A server showing a file with these contents.
fn with(contents: &str) -> Server {
    let mut s = Server::new();
    s.open(A, "/f", contents);
    s
}

/// A server showing the contents, without the bar that marks where each cursor is.
fn at(marked: &str) -> Server {
    let places: Vec<usize> = marked
        .match_indices('|')
        .enumerate()
        .map(|(before, (found, _))| found - before)
        .collect();
    let mut s = with(&marked.replace('|', ""));
    cursors(&mut s, &places);
    s
}

/// Puts cursors at these positions.
fn cursors(s: &mut Server, at: &[usize]) {
    let ranges: Vec<String> = at.iter().map(|at| format!("(list {at} {at})")).collect();
    let body = format!("(select! cx (list {}) 0)", ranges.join(" "));
    s.command("cursors", "C-c z", &body);
    s.run("C-c z");
}

/// The text with a bar where each cursor is.
fn marked(s: &Server) -> String {
    let mut text = s.text();
    for (anchor, head) in s.selection().into_iter().rev() {
        assert_eq!(anchor, head, "something is selected");
        text.insert(head, '|');
    }
    text
}

/// Runs the keys on the marked text and expects the other, with nothing said.
fn check(before: &str, keys: &str, after: &str) {
    let mut s = at(before);
    s.run(keys);
    assert_eq!(marked(&s), after, "{keys} on {before:?}");
    assert_eq!(s.heard(), Vec::<String>::new(), "{keys} on {before:?}");
}

/// Runs the keys on the marked text and expects the complaint, with the text kept.
fn refused(before: &str, keys: &str, after: &str, complaint: &str) {
    let mut s = at(before);
    s.run(keys);
    assert_eq!(marked(&s), after, "{keys} on {before:?}");
    assert_eq!(s.heard(), [complaint], "{keys} on {before:?}");
}

#[test]
fn transposing_characters_carries_one_further_each_time() {
    check("a|bcd", "C-t", "ba|cd");
    check("a|bcd", "C-t C-t C-t", "bcda|");
}

#[test]
fn at_the_end_of_a_line_the_two_characters_before_the_cursor_change_places() {
    check("ab|", "C-t", "ba|");
    check("abc|\nd", "C-t", "acb|\nd");
    // The last line, empty after a line break, and an empty line between others.
    check("ab\n|", "C-t", "a\nb|");
    check("ab\n|\ncd", "C-t", "a\nb|\ncd");
    // A line of one character swaps it with the break before it.
    check("x\na|", "C-t", "xa\n|");
}

#[test]
fn at_the_start_of_a_line_the_line_break_changes_places_with_the_first_character() {
    check("ab\n|cd", "C-t", "abc\n|d");
}

#[test]
fn at_the_start_of_the_buffer_there_are_no_two_characters_to_swap() {
    for (before, after) in [
        ("|", "|"),
        ("|ab", "|ab"),
        ("|\nab", "|\nab"),
        // As in Emacs, at the end of a first line of one character the cursor
        // has moved back by the time that is found out.
        ("a|", "|a"),
        ("é|\nbc", "|é\nbc"),
        ("\n|", "|\n"),
    ] {
        refused(before, "C-t", after, "Beginning of buffer");
    }
}

#[test]
fn characters_are_swapped_whole_however_many_bytes_they_take() {
    check("é|ß", "C-t", "ßé|");
    // A letter with a combining accent, and a family of three joined.
    check("e\u{301}|x", "C-t", "xe\u{301}|");
    check(
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}|\u{1f1ea}\u{1f1f8}",
        "C-t",
        "\u{1f1ea}\u{1f1f8}\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}|",
    );
}

#[test]
fn a_carriage_return_in_a_file_of_mixed_line_endings_counts_at_the_end_of_its_line() {
    // C-e leaves the cursor between the carriage return and the line feed.
    let mut s = with("ab\r\ncd\n");
    s.run("C-e C-t");
    assert_eq!(marked(&s), "a\rb|\ncd\n");
    // From the next line, the two are one line break.
    check("ab\r\n|cd\n", "C-t", "abc\r\n|d\n");
}

#[test]
fn several_cursors_each_swap_characters() {
    check("a|bc d|ef", "C-t", "ba|c ed|f");
    // Two next to each other swap pairs that only touch.
    check("a|bc|d", "C-t", "ba|dc|");
}

#[test]
fn of_cursors_that_would_move_the_same_character_only_the_first_acts() {
    check("a|b|cd", "C-t", "ba|cd");
    check("a|b|c|d", "C-t", "ba|dc|");
    check("ab|c|", "C-t", "acb|");
}

#[test]
fn a_cursor_with_nothing_to_swap_does_not_stop_the_others() {
    check("|ab c|d", "C-t", "|ab dc|");
    // The first goes back to the start, inside what the second swaps.
    check("é|\n|\nz", "C-t", "|\né|\nz");
}

#[test]
fn transposing_words_keeps_what_is_between_them() {
    check("one| two", "M-t", "two one|");
    check("one, (|three) four", "M-t", "three, (one|) four");
    check("foo\n\n|bar", "M-t", "bar\n\nfoo|");
}

#[test]
fn the_word_before_or_around_the_cursor_goes_after_the_next() {
    for before in ["|foo bar baz", "fo|o bar baz", "foo| bar baz"] {
        check(before, "M-t", "bar foo| baz");
    }
    // At the start of a word, the one before it is the first.
    check("foo |bar baz", "M-t", "bar foo| baz");
    check("foo b|ar baz", "M-t", "foo baz bar|");
    // Pressed again, the word is carried further.
    check("a| b c", "M-t M-t", "b c a|");
}

#[test]
fn blanks_before_the_first_word_of_the_buffer_go_with_it_as_in_emacs() {
    check("|  foo bar", "M-t", "bar   foo|");
}

#[test]
fn without_two_words_nothing_is_swapped() {
    for before in [
        "|foo",
        "foo|",
        "foo b|ar",
        "foo bar|",
        "foo bar |",
        "..|.",
        ".|.foo",
        "foo, bar.|",
    ] {
        refused(before, "M-t", before, "Don't have two things to transpose");
    }
    // An empty buffer has nothing to say.
    check("|", "M-t", "|");
}

#[test]
fn words_of_any_script_are_swapped_whole() {
    check("é| 漢字 x", "M-t", "漢字 é| x");
    check("straße|—İzmir", "M-t", "İzmir—straße|");
    check("e\u{301}te\u{301}| a", "M-t", "a e\u{301}te\u{301}|");
}

#[test]
fn several_cursors_each_swap_words() {
    check("a| bb. c| dd", "M-t", "bb a|. dd c|");
    // The second would move a word the first moves.
    check("a| b| c", "M-t", "b a| c");
    // One without two words leaves the others to act.
    check("a| b c d|", "M-t", "b a| c d|");
}

#[test]
fn case_changes_from_the_cursor_to_the_end_of_a_word() {
    check("|fOO bAR", "M-u", "FOO| bAR");
    check("f|OO bAR", "M-l", "foo| bAR");
    check("f|OO bAR", "M-c", "fOo| bAR");
    check("fOO| bAR", "M-c", "fOO Bar|");
    // What lies before the word is crossed and kept.
    check("|  .. hELLO!", "M-c", "  .. Hello|!");
    check("|1aBC x", "M-c", "1abc| x");
    check("|o'BRIEN", "M-c", "O|'BRIEN");
    check("|one two three", "M-u M-u", "ONE TWO| three");
}

#[test]
fn at_the_end_of_the_buffer_case_commands_say_nothing() {
    for key in ["M-u", "M-l", "M-c"] {
        check("|", key, "|");
        check("abc|", key, "abc|");
        // Only punctuation is left: the cursor crosses it.
        check("abc|...", key, "abc...|");
    }
}

#[test]
fn a_case_command_that_changes_nothing_adds_no_undo_step() {
    let mut s = Server::new();
    s.enter(A, "ABC");
    for keys in ["M-< M-u", "C-x h C-x C-u"] {
        s.run(keys);
        assert_eq!(s.text(), "ABC");
    }
    // Undo reaches the typing.
    s.run("C-/");
    assert_eq!(s.text(), "");
}

#[test]
fn upper_case_may_take_more_or_fewer_bytes() {
    // A sharp s and the "fi" ligature become two letters each.
    check("|straße x", "M-u", "STRASSE| x");
    check("|ﬁne x", "M-u", "FINE| x");
    // An n after an apostrophe grows, a dotless i shrinks.
    check("|ŉ x", "M-u", "ʼN| x");
    check("|ı x", "M-u", "I| x");
}

#[test]
fn lower_case_may_take_more_or_fewer_bytes() {
    // The dotted I of Turkish becomes an i and a combining dot.
    check("|İZMİR x", "M-l", "i\u{307}zmi\u{307}r| x");
    check("|STRAẞE x", "M-l", "straße| x");
    // A sigma that ends a word has its own form, but not one on its own.
    check("|ΟΔΟΣ x", "M-l", "οδος| x");
    check("ΟΔΟ|Σ x", "M-l", "ΟΔΟσ| x");
}

/// Each result is what Emacs gives.
#[test]
fn a_word_is_capitalized_with_title_case_letters() {
    for (word, capitalized) in [
        ("ß", "Ss"),
        ("ﬁNE", "Fine"),
        ("ǆEMO", "ǅemo"),
        ("Ǆ", "ǅ"),
        ("İSTANBUL", "İstanbul"),
        ("ΟΔΟΣ", "Οδος"),
        ("ΑΣ", "Ας"),
        ("ŉ", "ʼN"),
        ("ǰ", "J\u{30c}"),
        ("և", "Եւ"),
        ("ფა", "ფა"),
        ("ᾳ", "ᾼ"),
        ("ᾀ", "ᾈ"),
        ("ᾲ", "\u{1fba}\u{345}"),
        ("E\u{301}COLE", "E\u{301}cole"),
    ] {
        check(&format!("|{word} X"), "M-c", &format!("{capitalized}| X"));
    }
}

#[test]
fn several_cursors_each_change_case_whatever_the_lengths_become() {
    check("|ﬁ x |ŉ y |straße z", "M-u", "FI| x ʼN| y STRASSE| z");
    check("|İ x |ẞ y", "M-l", "i\u{307}| x ß| y");
    check("|ab |cd", "M-c", "Ab| Cd|");
}

#[test]
fn of_cursors_in_one_word_only_the_first_changes_it() {
    check("f|o|o bar", "M-c", "fOo| bar");
    check("|fo|o bar", "M-u", "FOO| bar");
    // Cursors before one word, in the blanks.
    check("a| | bb", "M-u", "a  BB|");
}

#[test]
fn a_region_changes_case_and_keeps_the_cursor_and_mark_at_its_ends() {
    let mut s = with("x straße ﬁn y");
    // From after "x " to after the ligature's word.
    s.run("C-f C-f C-SPC M-f M-f C-x C-u");
    assert_eq!(s.text(), "x STRASSE FIN y");
    assert_eq!(s.selection(), [(13, 13)]);
    s.run("C-x C-x");
    assert_eq!(s.selection(), [(13, 2)]);
    // The cursor is at the start now, and stays there.
    s.run("C-x C-l");
    assert_eq!(s.text(), "x strasse fin y");
    assert_eq!(s.selection(), [(2, 2)]);
    s.run("C-x C-x");
    assert_eq!(s.selection(), [(2, 13)]);
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn a_mark_after_a_region_stays_by_its_text() {
    let mut s = with("İİ ab");
    // Mark the end, then return and mark again over the first word only.
    s.command("marks", "C-c m", "(set-mark! cx (list 7))");
    s.command("pick", "C-c p", "(select! cx (list (list 0 4)) 0)");
    s.run("C-c m C-c p C-x C-l");
    assert_eq!(s.text(), "i\u{307}i\u{307} ab");
    assert_eq!(s.selection(), [(6, 6)]);
    // It was at the end, and is still.
    s.run("C-x C-x");
    assert_eq!(s.selection(), [(6, 9)]);
}

#[test]
fn another_persons_cursor_stays_by_its_text() {
    let mut s = Server::new();
    s.enter(A, "ﬁ ab");
    s.press(B, "M->");
    s.run("M-< M-u");
    s.enter(B, "!");
    assert_eq!(s.text(), "FI ab!");
}

#[test]
fn several_regions_change_case_together() {
    let mut s = with("ﬁa mid ŉb end");
    s.command(
        "pick",
        "C-c p",
        "(select! cx (list (list 0 4) (list 12 9)) 1)",
    );
    s.run("C-c p C-x C-u");
    assert_eq!(s.text(), "FIA mid ʼNB end");
    assert_eq!(s.selection(), [(3, 3), (8, 8)]);
    assert_eq!(s.heard(), Vec::<String>::new());
}

/// With one mark and two cursors the region is the primary one's, and the other
/// cursor may be within it.
#[test]
fn a_cursor_within_a_region_keeps_its_place_among_the_letters() {
    let mut s = with("ﬁ ab cd");
    s.command(
        "pick",
        "C-c p",
        "(select! cx (list (list 0 0) (list 6 6)) 0) (set-mark! cx (list 9))",
    );
    s.run("C-c p C-x C-u");
    assert_eq!(s.text(), "FI AB CD");
    assert_eq!(s.selection(), [(0, 0), (5, 5)]);
}

#[test]
fn changing_the_case_of_a_region_needs_a_mark() {
    for keys in ["C-x C-u", "C-x C-l"] {
        let mut s = with("Abc");
        s.run(keys);
        assert_eq!(s.heard(), ["The mark is not set, so there is no region"]);
        assert_eq!(s.text(), "Abc");
    }
}

#[test]
fn selecting_ends_when_a_word_changes_case() {
    for text in ["ab cd", "AB cd"] {
        let mut s = with(text);
        s.run("C-SPC M-u C-f");
        assert_eq!(s.selection(), [(3, 3)], "{text}");
    }
}

#[test]
fn each_command_is_one_undo_step_for_all_its_cursors() {
    let text = "xyZ ab\nxyZ cd";
    for keys in [
        "C-t",
        "M-t",
        "M-u",
        "M-l",
        "M-c",
        "C-SPC M-f C-x C-u",
        "C-SPC M-f C-x C-l",
    ] {
        let mut s = with(text);
        cursors(&mut s, &[1, 8]);
        s.run(keys);
        assert_ne!(s.text(), text, "{keys}");
        s.run("C-/");
        assert_eq!(s.text(), text, "{keys}");
        s.run("C-M-_");
        assert_ne!(s.text(), text, "{keys}");
        assert_eq!(s.heard(), Vec::<String>::new(), "{keys}");
    }
}

#[test]
fn a_buffer_that_cannot_be_changed_is_left_alone() {
    for keys in [
        "M-f C-t",
        "M-f M-t",
        "M-f M-u",
        "M-l",
        "M-f M-c",
        "C-x h C-x C-u",
        "C-x h C-x C-l",
    ] {
        let mut s = Server::new();
        // Something for the messages buffer to hold.
        s.run("C-x z");
        s.run("C-h e M-<");
        s.heard();
        let said = s.text();
        s.run(keys);
        let heard = s.heard();
        assert!(
            heard.len() == 1 && heard[0].contains("did nothing"),
            "{keys}: {heard:?}"
        );
        // Nothing but the refusal itself was added.
        let added = s.text().split_off(said.len());
        assert_eq!(added, format!("{}\n", heard[0]), "{keys}");
    }
}

#[test]
fn the_commands_work_in_a_prompt() {
    let mut s = with("x");
    s.run("C-x b a b C-t M-b M-u");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    assert_eq!(prompt.input(), "BA");
}

/// Run with \`--release -- --ignored --nocapture\`.
#[test]
#[ignore = "prints how long the commands take on a large line"]
fn timings_on_a_line_of_a_mebibyte() {
    const SIZE: usize = 1 << 20;
    let words = "word ".repeat(SIZE / 5);
    let one = "a".repeat(SIZE);
    let blanks = format!("ab{}cd", " ".repeat(SIZE - 4));
    for (text, place, keys) in [
        (&words, SIZE / 2, "C-t"),
        (&words, SIZE / 2, "M-t"),
        (&words, SIZE / 2, "M-u"),
        (&words, SIZE / 2, "M-l"),
        (&words, SIZE / 2, "M-c"),
        (&words, 0, "C-x h C-x C-u"),
        (&words, 0, "C-x h C-x C-l"),
        (&one, SIZE / 2, "C-t"),
        (&one, SIZE, "C-t"),
        (&one, SIZE / 2, "M-t"),
        (&one, 0, "M-u"),
        (&one, 0, "M-c"),
        (&one, 0, "C-x h C-x C-u"),
        (&blanks, 2, "M-t"),
        (&blanks, 2, "M-u"),
    ] {
        let kind = match text.as_bytes()[2] {
            b'r' => "short words",
            b'a' => "one word",
            _ => "blanks between two words",
        };
        let mut times = Vec::new();
        for _ in 0..5 {
            let mut s = with(text);
            cursors(&mut s, &[place]);
            let start = std::time::Instant::now();
            s.run(keys);
            times.push(start.elapsed());
        }
        times.sort();
        println!("{kind}, at {place}, {keys}: median {:?}", times[2]);
    }
}
