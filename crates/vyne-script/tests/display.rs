//! Display rules: where buffers are shown, whatever shows them.

use crate::common;

use common::*;
use vyne_core::*;

/// Each window's buffer, lines and whether it has the focus, in order.
fn shown(s: &Server) -> Vec<(String, usize, bool)> {
    let state = s.editor.session(A).unwrap();
    let focused = state.window().id;
    state
        .layout()
        .windows()
        .into_iter()
        .map(|id| {
            let window = state.windows().find(|window| window.id == id).unwrap();
            let open = s.editor.buffer(window.buffer).unwrap();
            (open.name().to_owned(), window.rows, id == focused)
        })
        .collect()
}

fn window(name: &str, rows: usize, focused: bool) -> (String, usize, bool) {
    (name.to_owned(), rows, focused)
}

/// A server whose first session has this many lines.
fn server(rows: usize) -> Server {
    let mut s = Server::new();
    s.send(Event::Viewport { session: A, rows });
    s
}

fn rule(s: &mut Server, code: &str) {
    s.eval(code).unwrap();
}

const HELP_BELOW: &str =
    r#"(display-rule! "help" (list "name" "*help*") (list "split-below") 30 #f)"#;

#[test]
fn a_rule_says_where_help_opens_and_closing_it_gives_the_room_back() {
    let mut s = server(21);
    rule(&mut s, HELP_BELOW);
    s.run("C-h f u n d o RET");
    assert_eq!(
        shown(&s),
        [window("*scratch*", 14, true), window("*help*", 6, false)]
    );
    // The window showing it serves again.
    s.run("C-h f r e d o RET");
    assert_eq!(shown(&s).len(), 2);
    // Leaving help from its window closes it, and the keyboard goes back.
    s.run("C-x o");
    assert!(shown(&s)[1].2);
    s.run("q");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
}

#[test]
fn a_rule_holds_for_files_opened_and_for_switching_to_them() {
    let mut s = server(20);
    rule(
        &mut s,
        r#"(display-rule! "logs" (list "pattern" "\\.log$") (list "split-right") #f #t)"#,
    );
    s.open(A, "/a.log", "log\n");
    assert_eq!(
        shown(&s),
        [window("*scratch*", 20, false), window("a.log", 20, true)]
    );
    // Open already, by switching to it from elsewhere.
    s.run("C-x 1 C-x b * s c r a t c h * M-RET");
    assert_eq!(shown(&s), [window("*scratch*", 20, true)]);
    s.run("C-x b a . l o g M-RET");
    assert_eq!(
        shown(&s),
        [window("*scratch*", 20, false), window("a.log", 20, true)]
    );
    s.run("C-x 1 C-x b * s c r a t c h * M-RET C-x 4 b a . l o g M-RET");
    // The rule says which other window, and only one is made.
    assert_eq!(
        shown(&s),
        [window("*scratch*", 20, false), window("a.log", 20, true)]
    );
    // Opening it again goes to the window that shows it.
    s.run("C-x o");
    s.open(A, "/a.log", "");
    assert_eq!(shown(&s).len(), 2);
    assert_eq!(shown(&s)[1], window("a.log", 20, true));
}

#[test]
fn killing_the_buffer_a_window_was_made_for_closes_it() {
    let mut s = server(20);
    rule(
        &mut s,
        r#"(display-rule! "logs" (list "name" "a.log") (list "split-below") #f #f)"#,
    );
    s.open(A, "/a.log", "");
    assert_eq!(
        shown(&s),
        [window("*scratch*", 10, true), window("a.log", 9, false)]
    );
    s.run("C-x k a . l o g M-RET");
    assert_eq!(shown(&s), [window("*scratch*", 20, true)]);
}

#[test]
fn a_buffer_kept_elsewhere_does_not_fill_a_window_left_empty() {
    let mut s = server(20);
    s.open(A, "/keep", "");
    s.open(A, "/a.log", "");
    s.open(A, "/c", "");
    // Shown in order: keep, a.log, c. The rule comes after.
    rule(
        &mut s,
        r#"(display-rule! "logs" (list "name" "a.log") (list "split-below") #f #f)"#,
    );
    s.run("C-x k c M-RET");
    assert_eq!(shown(&s), [window("keep", 20, true)]);
}

#[test]
fn a_procedure_matches_what_a_command_shows() {
    let mut s = server(20);
    rule(
        &mut s,
        r#"(display-rule! "messages"
             (lambda (cx name) (equal? name "*messages*"))
             (list "split-below") #f #f)"#,
    );
    s.run("C-h e");
    assert_eq!(
        shown(&s),
        [
            window("*scratch*", 10, true),
            window("*messages*", 9, false)
        ]
    );
    // It matches no other.
    rule(&mut s, r#"(remove-display-rule! "help")"#);
    s.run("C-x 1 C-h b");
    assert_eq!(shown(&s), [window("*help*", 20, true)]);
}

#[test]
fn where_a_rule_cannot_be_followed_the_next_place_or_this_window_serves() {
    // Too short to divide.
    let mut s = server(4);
    rule(&mut s, HELP_BELOW);
    s.run("C-h b");
    assert_eq!(shown(&s), [window("*help*", 4, true)]);
    assert!(s.heard().is_empty());
    // The next place is taken.
    let mut s = server(4);
    rule(
        &mut s,
        r#"(display-rule! "help" (list "name" "*help*")
             (list "split-below" "split-right") #f #f)"#,
    );
    s.run("C-h b");
    assert_eq!(shown(&s)[1], window("*help*", 4, false));
    // A client that draws one window.
    let mut s = server(20);
    s.send(Event::Drawing {
        session: A,
        splits: false,
        floats: false,
        tabs: false,
        clipboard: false,
    });
    rule(&mut s, HELP_BELOW);
    s.run("C-h b");
    assert_eq!(shown(&s), [window("*help*", 20, true)]);
}

#[test]
fn later_rules_come_first_and_a_rule_replaced_keeps_its_place() {
    let mut s = server(20);
    rule(&mut s, HELP_BELOW);
    rule(
        &mut s,
        r#"(display-rule! "everything" (list "any") (list "split-right") #f #f)"#,
    );
    s.run("C-h b");
    assert_eq!(shown(&s)[1], window("*help*", 20, false));
    rule(&mut s, r#"(remove-display-rule! "everything")"#);
    s.run("C-x 1 C-h b");
    // 30 percent of the 19 lines left beside a status line.
    assert_eq!(shown(&s)[1].1, 5);
    // Vyne's own rule can be replaced.
    rule(
        &mut s,
        r#"(remove-display-rule! "help")
           (remove-display-rule! "messages")
           (display-rule! "default" (list "any") (list "other-window") #f #f)"#,
    );
    s.run("C-x 1 C-h e");
    assert_eq!(shown(&s)[1].0, "*messages*");
    assert!(shown(&s)[0].2);
}

#[test]
fn a_rule_can_match_a_mode() {
    let mut s = server(20);
    rule(
        &mut s,
        r#"(display-rule! "help" (list "mode" "help-mode") (list "split-below") #f #t)"#,
    );
    s.run("C-h b");
    assert_eq!(
        shown(&s),
        [window("*scratch*", 10, false), window("*help*", 9, true)]
    );
}

#[test]
fn another_window_is_another_whatever_the_rule_says() {
    // Vyne's own rule keeps to this window: asked for another, one is made.
    let mut s = server(20);
    rule(&mut s, r#"(remove-display-rule! "messages")"#);
    s.run("C-x 4 b * m e s s a g e s * M-RET");
    assert_eq!(
        shown(&s),
        [
            window("*scratch*", 10, false),
            window("*messages*", 9, true)
        ]
    );
    // Even for the buffer this window shows already.
    s.run("C-x 1 C-x 4 b * m e s s a g e s * M-RET");
    assert_eq!(shown(&s).len(), 2);
    assert!(shown(&s)[1].2);
    // A rule that does not take the focus gives it here, since it was asked.
    let mut s = server(21);
    rule(&mut s, HELP_BELOW);
    s.run("C-h b C-x 4 b * h e l p * M-RET");
    assert_eq!(
        shown(&s),
        [window("*scratch*", 14, false), window("*help*", 6, true)]
    );
    // A file that has yet to be read goes where it was asked to.
    let mut s = server(20);
    s.run("C-x 4 f / b RET");
    assert_eq!(
        shown(&s).len(),
        1,
        "nothing is divided until there is a file"
    );
    let request = s.asked.iter().find_map(|effect| match effect {
        Effect::ReadFile { request, .. } => Some(*request),
        _ => None,
    });
    s.send(Event::FileRead {
        request: request.expect("the file is asked for"),
        result: Ok(Loaded {
            new_format: Default::default(),
            settings: Default::default(),
            path: "/b".into(),
            recovery: None,
            file: None,
        }),
    });
    assert_eq!(shown(&s).len(), 2, "{:?}", shown(&s));
    assert!(shown(&s)[1].2);
    assert_eq!(shown(&s)[1].0, "b");
}

#[test]
fn a_hook_waits_until_the_keyboard_reaches_the_window() {
    let mut s = server(20);
    rule(
        &mut s,
        r#"(add-hook! "file-opened-hook" "greet" (lambda (cx) (message! cx "opened")))
           (display-rule! "logs" (list "name" "a.log") (list "split-below") #f #f)"#,
    );
    s.heard();
    s.open(A, "/a.log", "");
    s.run("C-n");
    assert!(!s.heard().contains(&"opened".to_owned()));
    s.run("C-x o");
    assert!(s.heard().contains(&"opened".to_owned()));
}

#[test]
fn a_rule_that_makes_no_sense_is_refused() {
    let mut s = Server::new();
    for wrong in [
        r#"(display-rule! "r" (list "size") (list "this-window") #f #t)"#,
        r#"(display-rule! "r" (list "any") (list "nowhere") #f #t)"#,
        r#"(display-rule! "r" (list "any") (list) #f #t)"#,
        r#"(display-rule! "r" (list "any") (list "this-window") 100 #t)"#,
        r#"(display-rule! "r" (list "pattern" "(") (list "this-window") #f #t)"#,
        r#"(display-rule! "r" (list "name") (list "this-window") #f #t)"#,
        r#"(display-rule! " " (list "any") (list "this-window") #f #t)"#,
    ] {
        assert!(s.eval(wrong).is_err(), "{wrong}");
    }
    // Only Vyne's own.
    assert_eq!(s.editor.display_rules().iter().count(), 33);
}

#[test]
fn buffers_come_to_two_windows_and_the_first_is_left_to_the_user() {
    let mut s = server(20);
    rule(
        &mut s,
        r#"(display-rule! "help" (list "name" "*help*") (list "split-right") #f #t)"#,
    );
    s.open(A, "/a", "");
    // Help is to be beside the file, with the keyboard.
    s.run("C-h b");
    assert_eq!(
        shown(&s),
        [window("a", 20, false), window("*help*", 20, true)]
    );
    // At two windows, one meant to be below takes the right one.
    rule(
        &mut s,
        r#"(display-rule! "logs" (list "pattern" "\\.log$")
             (list "split-below" "popup-bottom") #f #f)"#,
    );
    s.run("C-x o");
    s.open(A, "/b.log", "");
    assert_eq!(
        shown(&s),
        [window("a", 20, true), window("b.log", 20, false)]
    );
    // From there, neither window may be taken without the keyboard: it floats.
    s.run("C-x o");
    s.open(A, "/c.log", "");
    assert_eq!(
        shown(&s)[..2].iter().map(|w| &w.0).collect::<Vec<_>>(),
        ["a", "b.log"]
    );
    assert_eq!(shown(&s)[2].0, "c.log");
    // One that takes the keyboard takes the window it is in.
    s.run("C-g C-h b");
    assert_eq!(
        shown(&s),
        [window("a", 20, false), window("*help*", 20, true)]
    );
    // Opening a file in the first window fills it, and splitting is not limited.
    s.run("C-x o");
    s.open(A, "/d", "");
    assert_eq!(shown(&s)[0], window("d", 20, true));
    s.run("C-x 3");
    assert_eq!(shown(&s).len(), 3);
    // More windows where more are allowed.
    rule(&mut s, "(set-setting! 'window-limit 3)");
    s.run("C-x 1 C-h b C-x o");
    s.open(A, "/e.log", "");
    assert_eq!(shown(&s).len(), 3, "{:?}", shown(&s));
}

/// A server of this many lines whose *help* is kept in a panel at an edge.
fn panelled(rows: usize, edge: &str) -> Server {
    let mut s = server(rows);
    rule(
        &mut s,
        &format!(r#"(display-rule! "help" (list "name" "*help*") (list "panel-{edge}") 30 #f)"#),
    );
    s.run("C-h b");
    s
}

#[test]
fn a_panel_stays_at_its_edge_while_the_other_windows_are_arranged() {
    let mut s = panelled(21, "bottom");
    let panel = window("*help*", 6, false);
    assert_eq!(shown(&s), [window("*scratch*", 14, true), panel.clone()]);
    // Splitting and closing the other windows leaves it where it is.
    s.run("C-x 2");
    assert_eq!(shown(&s).len(), 3);
    assert_eq!(shown(&s)[2], panel);
    s.run("C-x 0");
    assert_eq!(shown(&s), [window("*scratch*", 14, true), panel.clone()]);
    s.run("C-x 3 C-x 1");
    assert_eq!(shown(&s), [window("*scratch*", 14, true), panel.clone()]);
    // It shows another help page in the same place.
    s.run("C-h f u n d o RET");
    assert_eq!(shown(&s).len(), 2);
}

#[test]
fn a_panel_with_the_keyboard_is_not_split_and_closes_by_itself() {
    let mut s = panelled(21, "bottom");
    s.run("C-x o");
    assert!(shown(&s)[1].2);
    s.run("C-x 2");
    s.run("C-x 3");
    s.run("C-x 1");
    assert_eq!(shown(&s).len(), 2);
    assert_eq!(
        s.heard(),
        [
            "A panel cannot be split",
            "A panel cannot be split",
            "A panel cannot be the only window"
        ]
    );
    s.run("C-x 0");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    // Leaving help with q closes it too, and so does C-x o going round.
    let mut s = panelled(21, "bottom");
    s.run("C-x o q");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    let mut s = panelled(21, "bottom");
    s.run("C-x o C-x o");
    assert!(shown(&s)[0].2);
}

#[test]
fn the_only_window_that_is_not_a_panel_stays() {
    let mut s = panelled(21, "left");
    s.run("C-x 0");
    assert_eq!(shown(&s).len(), 2);
    assert_eq!(s.heard(), ["This is the only window that is not a panel"]);
}

#[test]
fn panels_at_the_top_and_bottom_span_those_at_the_sides() {
    let mut s = panelled(21, "left");
    rule(
        &mut s,
        r#"(display-rule! "messages" (list "name" "*messages*")
             (list "panel-bottom") #f #f)"#,
    );
    s.run("C-h e");
    assert_eq!(
        shown(&s),
        [
            window("*help*", 15, false),
            window("*scratch*", 15, true),
            window("*messages*", 5, false)
        ]
    );
}

#[test]
fn another_window_is_never_a_panel() {
    let mut s = panelled(21, "bottom");
    s.open(A, "/a", "");
    // There is one window beside the panel, so another is made.
    s.run("C-x 4 b * s c r a t c h * M-RET");
    assert_eq!(
        shown(&s).iter().map(|w| w.0.as_str()).collect::<Vec<_>>(),
        ["a", "*scratch*", "*help*"]
    );
    // From the panel, the first of the others serves.
    s.run("C-x o");
    assert!(shown(&s)[2].2);
    s.run("C-x 4 b a M-RET");
    assert_eq!(shown(&s).len(), 3);
    assert!(shown(&s)[0].2);
}

#[test]
fn a_rule_that_splits_leaves_a_panel_whole() {
    let mut s = panelled(30, "bottom");
    rule(
        &mut s,
        r#"(display-rule! "messages" (list "name" "*messages*")
             (list "split-below") #f #f)"#,
    );
    s.run("C-x o C-h e");
    let names: Vec<String> = shown(&s).into_iter().map(|w| w.0).collect();
    assert_eq!(names, ["*scratch*", "*messages*", "*help*"]);
    assert!(shown(&s)[2].2);
}

#[test]
fn killing_what_a_panel_shows_closes_it() {
    let mut s = panelled(21, "bottom");
    s.run("C-x k * h e l p * M-RET");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    // And with the keyboard in it.
    let mut s = panelled(21, "bottom");
    s.run("C-x o C-x k * h e l p * M-RET");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
}

#[test]
fn a_panel_there_is_no_room_for_is_passed_over() {
    let s = panelled(4, "bottom");
    assert_eq!(shown(&s), [window("*help*", 4, true)]);
}

/// Rules that pop *help* up at a place, and *messages* up at the bottom.
fn popping(rows: usize, place: &str) -> Server {
    let mut s = server(rows);
    rule(
        &mut s,
        &format!(
            r#"(display-rule! "help" (list "name" "*help*") (list "popup-{place}") 30 #f)
               (display-rule! "messages" (list "name" "*messages*")
                 (list "popup-bottom") 30 #f)"#
        ),
    );
    s
}

fn names(s: &Server) -> Vec<String> {
    shown(s).into_iter().map(|window| window.0).collect()
}

#[test]
fn a_popup_is_put_away_and_brought_back_with_its_buffer() {
    let mut s = popping(21, "bottom");
    s.run("C-h b");
    let up = [window("*scratch*", 14, true), window("*help*", 6, false)];
    assert_eq!(shown(&s), up);
    s.run("C-x w p");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    // Brought back, it takes the keyboard.
    s.run("C-x w p");
    assert_eq!(names(&s), ["*scratch*", "*help*"]);
    assert!(shown(&s)[1].2);
    s.run("q");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
}

#[test]
fn cancelling_puts_a_popup_away_once_there_is_nothing_else_to_cancel() {
    let mut s = popping(21, "bottom");
    s.run("C-h b");
    // A selection goes first.
    s.run("C-SPC C-g");
    assert_eq!(names(&s), ["*scratch*", "*help*"]);
    // So do the keys of a sequence, and an argument.
    s.run("C-x C-g");
    s.run("C-u C-g");
    assert_eq!(names(&s), ["*scratch*", "*help*"]);
    // And a prompt.
    s.run("M-x C-g");
    assert_eq!(names(&s), ["*scratch*", "*help*"]);
    s.run("C-g");
    assert_eq!(names(&s), ["*scratch*"]);
}

#[test]
fn popups_take_turns() {
    let mut s = popping(21, "bottom");
    s.run("C-h b C-h e");
    assert_eq!(names(&s), ["*scratch*", "*messages*"]);
    s.run("C-x w n");
    assert_eq!(names(&s), ["*scratch*", "*help*"]);
    s.run("C-x w n");
    assert_eq!(names(&s), ["*scratch*", "*messages*"]);
    // The one up last is the one brought back.
    s.run("C-x w p C-x w n");
    assert_eq!(names(&s), ["*scratch*", "*messages*"]);
    // One killed leaves the turns.
    s.run("C-x w n");
    assert_eq!(names(&s), ["*scratch*", "*help*"]);
    s.run("C-x k * h e l p * M-RET");
    assert_eq!(names(&s), ["*scratch*"]);
    s.run("C-x w p");
    assert_eq!(names(&s), ["*scratch*", "*messages*"]);
}

#[test]
fn a_popup_shows_only_its_buffer_and_is_neither_split_nor_alone() {
    let mut s = popping(21, "bottom");
    s.run("C-h b C-x o");
    s.run("C-x 2");
    s.run("C-x 1");
    assert_eq!(
        s.heard(),
        [
            "A popup cannot be split",
            "A popup cannot be the only window"
        ]
    );
    // Another buffer asked for from it goes where the keyboard came from.
    s.run("C-x b * s c r a t c h * M-RET");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    // Leaving only one other window puts it away too.
    s.run("C-x w p C-x o C-x 1");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
}

#[test]
fn a_floating_popup_takes_no_room_from_the_other_windows() {
    let mut s = popping(21, "float");
    s.run("C-h b");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    let state = s.editor.session(A).unwrap();
    let (float, share) = state.floating().unwrap();
    assert_eq!(share, 3_000);
    let rows = state.windows().find(|w| w.id == float).unwrap().rows;
    assert_eq!(rows, 5);
    // The keyboard goes round to it, and cancelling from it puts it away.
    s.run("C-x o");
    assert_eq!(s.editor.session(A).unwrap().window().id, float);
    s.run("C-g");
    assert!(s.editor.session(A).unwrap().floating().is_none());
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
}

#[test]
fn a_client_that_floats_nothing_has_the_popup_at_the_bottom() {
    let mut s = popping(21, "float");
    s.send(Event::Drawing {
        session: A,
        splits: true,
        floats: false,
        tabs: false,
        clipboard: false,
    });
    s.run("C-h b");
    assert_eq!(names(&s), ["*scratch*", "*help*"]);
}

/// The labels of the tabs of the window with the focus, the one shown in brackets and
/// a preview marked.
fn tabs(s: &Server) -> Vec<String> {
    let window = s.editor.session(A).unwrap().window();
    let tabs = s.editor.tabs(window).into_iter();
    tabs.map(|tab| {
        let preview = if tab.preview { "?" } else { "" };
        match tab.active {
            true => format!("[{}{preview}]", tab.label),
            false => format!("{}{preview}", tab.label),
        }
    })
    .collect()
}

#[test]
fn a_window_has_a_tab_for_each_buffer_it_has_shown() {
    let mut s = server(21);
    for name in ["a", "b", "c"] {
        s.open(A, &format!("/t/{name}"), name);
    }
    assert_eq!(tabs(&s), ["*scratch*", "a", "b", "[c]"]);
    s.run("C-<prior> C-x w b");
    assert_eq!(tabs(&s), ["*scratch*", "[b]", "a", "c"]);
    s.run("C-x w k");
    assert_eq!(tabs(&s), ["*scratch*", "[a]", "c"]);
    // Going round, and the buffer taken off is still open.
    s.run("C-u 2 C-<next>");
    assert_eq!(tabs(&s), ["[*scratch*]", "a", "c"]);
    s.run("C-x b b RET");
    assert_eq!(tabs(&s), ["*scratch*", "a", "c", "[b]"]);
    // A window split off has the same line, and a tab can go over to it.
    s.run("C-x 3 C-x w o");
    assert_eq!(tabs(&s), ["*scratch*", "a", "c", "[b]"]);
    s.run("C-x o");
    assert_eq!(tabs(&s), ["*scratch*", "a", "[c]"]);
    // A click shows a tab's buffer, and takes the tab off.
    let state = s.editor.session(A).unwrap();
    let here = state.window().id;
    let other = state.windows().find(|window| window.id != here).unwrap();
    let (other, buffer) = (other.id, other.buffer);
    for close in [false, true] {
        s.send(Event::Tab {
            session: A,
            window: other,
            buffer,
            close,
        });
        s.settle();
    }
    assert!(
        !tabs(&s).iter().any(|tab| tab.contains('b')),
        "{:?}",
        tabs(&s)
    );
}

#[test]
fn a_preview_gives_its_tab_to_the_next_until_it_is_typed_in_or_kept() {
    let mut s = server(21);
    s.eval(
        r#"(define-command "peek" "test" "Look." "C-t"
             (lambda (cx)
               (preview-tab! cx)
               (open-file! cx (string-append "/t/" (number->string (prefix-argument cx))))))
           (bind-key "C-t" "peek")"#,
    )
    .unwrap();
    let peek = |s: &mut Server, name: &str| {
        s.run(&format!("C-u {name} C-t"));
        loaded_file(s, &format!("/t/{name}"));
    };
    peek(&mut s, "1");
    peek(&mut s, "2");
    assert_eq!(tabs(&s), ["*scratch*", "[2?]"]);
    s.run("x");
    assert_eq!(tabs(&s), ["*scratch*", "[2]"]);
    peek(&mut s, "3");
    s.run("C-x w RET");
    peek(&mut s, "4");
    assert_eq!(tabs(&s), ["*scratch*", "2", "3", "[4?]"]);
}

#[test]
fn a_tab_line_takes_two_lines_of_a_window_that_has_one() {
    let mut s = server(21);
    s.send(Event::Drawing {
        session: A,
        splits: true,
        floats: true,
        tabs: true,
        clipboard: false,
    });
    assert_eq!(shown(&s), [window("*scratch*", 19, true)]);
    // A popup has none.
    s.run("C-h e");
    let state = s.editor.session(A).unwrap();
    assert!(!state.window().tab_line && state.popup() == Some(state.window().id));
    s.run("C-g");
    s.eval("(set-setting! 'tab-line #f)").unwrap();
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    s.run("M-x t o g g l e - t a b - l i n e RET");
    assert_eq!(shown(&s), [window("*scratch*", 19, true)]);
    s.run("M-x t o g g l e - t a b - l i n e RET");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    // The keys go between the tabs all the same.
    s.open(A, "/t/other", "x");
    assert_eq!(shown(&s), [window("other", 21, true)]);
    s.run("C-<prior>");
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
}

#[test]
fn a_panel_is_resized_and_balancing_gives_it_its_size_back() {
    let mut s = panelled(21, "bottom");
    s.run("C-x o C-x ^");
    assert_eq!(
        shown(&s),
        [window("*scratch*", 13, false), window("*help*", 7, true)]
    );
    // From the other window the panel keeps what it was given.
    s.run("C-x o C-x 2 C-x 1");
    assert_eq!(shown(&s)[1].1, 7);
    s.run("C-x o M-x m a x i m i z e - w i n d o w RET");
    assert_eq!(shown(&s)[1].1, 18);
    s.run("M-x m i n i m i z e - w i n d o w RET");
    assert_eq!(shown(&s)[1].1, 2);
    s.run("C-x +");
    assert_eq!(shown(&s)[1].1, 6);
}

#[test]
fn a_panel_at_a_side_takes_percent_of_the_width() {
    let mut s = panelled(21, "left");
    s.run("C-x o C-u 1 0 C-x }");
    let state = s.editor.session(A).unwrap();
    // The panel is the first part, so the share of the rest shrinks.
    assert!(matches!(state.layout(), Layout::Split { share: 6_000, .. }));
}

#[test]
fn a_popup_keeps_the_size_it_is_given_until_balanced() {
    let mut s = popping(21, "bottom");
    s.run("C-h f u n d o RET");
    let height = |s: &Server| shown(s)[1].1;
    let made = height(&s);
    s.run("C-x o C-u 3 C-x ^");
    assert_eq!(height(&s), made + 3);
    // Put away and brought back, and popped up by its rule again.
    s.run("C-x w p C-x w p");
    assert_eq!(height(&s), made + 3);
    s.run("C-x w p C-h f r e d o RET");
    assert_eq!(height(&s), made + 3);
    s.run("C-x +");
    assert_eq!(height(&s), made);
}

#[test]
fn a_floating_popup_changes_height_and_width() {
    let mut s = popping(21, "float");
    s.run("C-h f u n d o RET C-x w p C-x w p");
    let height = |s: &Server| s.editor.session(A).unwrap().window().rows;
    let made = height(&s);
    s.run("C-u 2 C-x ^");
    assert_eq!(height(&s), made + 2);
    let wide = |s: &Server| s.editor.session(A).unwrap().float_width();
    assert_eq!(wide(&s), 8_000);
    s.run("C-u 1 0 C-x }");
    assert_eq!(wide(&s), 9_000);
    s.run("C-u 3 0 C-x {");
    assert_eq!(wide(&s), 6_000);
    // The size is the popup's, until balanced.
    s.run("C-x w p C-x w p");
    assert_eq!((height(&s), wide(&s)), (made + 2, 6_000));
    s.run("C-x +");
    assert_eq!((height(&s), wide(&s)), (made, 8_000));
    s.run("M-x m a x i m i z e - w i n d o w RET");
    assert_eq!((height(&s), wide(&s)), (20, 10_000));
    s.run("M-x m i n i m i z e - w i n d o w RET");
    assert_eq!(wide(&s), 2_000);
    // Dragged edges say either, and are held to what it may have.
    let window = s.editor.session(A).unwrap().window().id;
    s.send(Event::Float {
        session: A,
        window,
        width: Some(7_000),
        height: None,
    });
    assert_eq!(wide(&s), 7_000);
    s.send(Event::Float {
        session: A,
        window,
        width: Some(0),
        height: Some(u16::MAX),
    });
    assert_eq!((height(&s), wide(&s)), (20, 2_000));
}

#[test]
fn a_rule_gives_a_floating_popup_lines_and_columns() {
    let mut s = server(101);
    rule(
        &mut s,
        r#"(display-rule! "help" (list "name" "*help*") (list "popup-float")
             (list 'lines 7 'columns 40) #f)"#,
    );
    let room = 233;
    s.send(Event::Width {
        session: A,
        columns: room,
    });
    s.run("C-h f u n d o RET");
    let help = |s: &Server| {
        let mut windows = s.editor.session(A).unwrap().windows();
        let help =
            windows.find(|window| s.editor.buffer(window.buffer).unwrap().name() == "*help*");
        help.map(|window| (window.id, window.rows)).unwrap()
    };
    // Its margin, and what a client draws round it.
    s.send(Event::Columns {
        session: A,
        window: help(&s).0,
        columns: 178,
        margin: 5,
    });
    assert_eq!(help(&s).1, 7);
    let state = s.editor.session(A).unwrap();
    // The client keeps 186 - 183 columns for what it draws round the text.
    let columns = room * usize::from(state.float_width()) / usize::from(WHOLE);
    assert_eq!(columns, 40 + 5 + 3);
}

#[test]
fn a_window_is_given_a_width_in_columns() {
    let mut s = server(21);
    s.run("C-x 3");
    s.heard();
    let ask = "M-x s e t - w i n d o w - w i d t h RET";
    s.run(&format!("{ask} 3 0 RET"));
    assert_eq!(s.heard(), ["How wide the windows are is not known"]);
    // A hundred columns, of which each half takes five beside its text.
    s.send(Event::Width {
        session: A,
        columns: 100,
    });
    let window = s.editor.session(A).unwrap().window().id;
    let says = |s: &mut Server| {
        s.send(Event::Columns {
            session: A,
            window,
            columns: 45,
            margin: 5,
        })
    };
    says(&mut s);
    let second = |s: &Server| match s.editor.session(A).unwrap().layout() {
        Layout::Split { share, .. } => share,
        Layout::Window(_) => panic!("one window"),
    };
    // The window with the keyboard is the first of the two.
    s.run(&format!("{ask} 3 0 RET"));
    assert_eq!(second(&s), 6_500);
    says(&mut s);
    s.run(&format!("C-u 6 0 {ask}"));
    assert_eq!(second(&s), 3_500);
    // What is not a number is asked for again.
    s.run(&format!("{ask} x RET"));
    assert_eq!(s.heard(), ["Please enter a whole number above zero"]);
    s.run("C-g");
    s.run("C-x 1");
    s.heard();
    s.run(&format!("C-u 3 0 {ask}"));
    assert_eq!(s.heard(), ["No window beside this one to take room from"]);
}

#[test]
fn a_panel_is_given_a_width_in_columns() {
    let mut s = panelled(21, "right");
    s.run("C-x o");
    s.send(Event::Width {
        session: A,
        columns: 200,
    });
    let window = s.editor.session(A).unwrap().window().id;
    s.send(Event::Columns {
        session: A,
        window,
        columns: 55,
        margin: 5,
    });
    s.run("C-u 3 5 M-x s e t - w i n d o w - w i d t h RET");
    let layout = s.editor.session(A).unwrap().layout();
    assert!(matches!(layout, Layout::Split { share: 2_000, .. }));
}

#[test]
fn a_panel_is_resized_by_dragging_the_division_beside_it() {
    let mut s = panelled(21, "bottom");
    let state = s.editor.session(A).unwrap();
    let panel = state.layout().windows()[1];
    s.send(Event::Divide {
        session: A,
        window: panel,
        share: 5_000,
    });
    assert_eq!(shown(&s)[1].1, 10);
    // The size is the panel's, so it holds as the other windows are arranged.
    s.run("C-x 2 C-x 1");
    assert_eq!(shown(&s)[1].1, 10);
    // A panel at the top or left is before its division, named by what follows.
    let mut s = panelled(21, "left");
    let rest = s.editor.session(A).unwrap().layout().windows()[1];
    s.send(Event::Divide {
        session: A,
        window: rest,
        share: 6_000,
    });
    s.run("C-x 2 C-x 1");
    let layout = s.editor.session(A).unwrap().layout();
    assert!(matches!(layout, Layout::Split { share: 6_000, .. }));
}

#[test]
fn a_width_in_columns_is_exact_on_either_side() {
    // As a client counts the second part's columns, rounding down.
    let columns = |share: u16, room: usize| room * usize::from(share) / usize::from(WHOLE);
    // Each part keeps a twentieth of the room, so none here is too narrow to ask.
    for room in [97, 233, 601] {
        let mut s = server(21);
        s.run("C-x 3");
        s.send(Event::Width {
            session: A,
            columns: room,
        });
        let ask = "M-x s e t - w i n d o w - w i d t h RET";
        for (other, wanted) in [(false, 31), (true, 47)] {
            if other {
                s.run("C-x o");
            }
            let window = s.editor.session(A).unwrap().window().id;
            s.send(Event::Columns {
                session: A,
                window,
                columns: 20,
                margin: 4,
            });
            s.run(&format!("C-u {} {} {ask}", wanted / 10, wanted % 10));
            let Layout::Split { share, .. } = s.editor.session(A).unwrap().layout() else {
                panic!("one window");
            };
            let second = columns(share, room);
            let found = if other { second } else { room - second };
            assert_eq!(found, wanted + 4, "of {room}");
        }
    }
}

#[test]
fn a_rule_gives_lines_to_a_window_above_or_below() {
    for place in ["split-below", "panel-bottom", "popup-bottom", "popup-float"] {
        // More lines than a percent could say each of.
        let mut s = server(301);
        rule(
            &mut s,
            &format!(
                r#"(display-rule! "help" (list "name" "*help*") (list "{place}") (list 'lines 7) #f)"#
            ),
        );
        s.run("C-h f u n d o RET");
        let state = s.editor.session(A).unwrap();
        let rows = |s: &Server| {
            let state = s.editor.session(A).unwrap();
            let mut windows = state.windows();
            let help =
                windows.find(|window| s.editor.buffer(window.buffer).unwrap().name() == "*help*");
            help.unwrap().rows
        };
        assert!(state.windows().count() == 2, "{place}");
        assert_eq!(rows(&s), 7, "{place}");
        // It is the size it was made with.
        s.run("C-x +");
        assert_eq!(rows(&s), 7, "{place}");
    }
}

#[test]
fn a_popup_of_so_many_lines_keeps_what_it_is_given() {
    let mut s = server(101);
    rule(
        &mut s,
        r#"(display-rule! "help" (list "name" "*help*") (list "popup-bottom") (list 'lines 7) #f)"#,
    );
    s.run("C-h f u n d o RET C-x o C-u 3 C-x ^");
    assert_eq!(shown(&s)[1].1, 10);
    s.run("C-x w p C-x w p");
    assert_eq!(shown(&s)[1].1, 10);
    s.run("C-x +");
    assert_eq!(shown(&s)[1].1, 7);
    // In a room of another height it comes up with its lines again.
    s.run("C-x w p");
    s.send(Event::Viewport {
        session: A,
        rows: 57,
    });
    s.run("C-x w p");
    assert_eq!(shown(&s)[1].1, 7);
}

#[test]
fn a_rule_gives_columns_to_a_window_beside_the_others() {
    for place in ["split-right", "panel-left", "panel-right", "popup-right"] {
        let rules = format!(
            r#"(display-rule! "help" (list "name" "*help*") (list "{place}") (list 'columns 41) #f)"#
        );
        let mut s = server(21);
        rule(&mut s, &rules);
        let room = 233;
        s.send(Event::Width {
            session: A,
            columns: room,
        });
        let window = s.editor.session(A).unwrap().window().id;
        s.send(Event::Columns {
            session: A,
            window,
            columns: 228,
            margin: 5,
        });
        s.run("C-h f u n d o RET");
        let share = |s: &Server| match s.editor.session(A).unwrap().layout() {
            Layout::Split { share, .. } => share,
            Layout::Window(_) => panic!("one window"),
        };
        let found = |s: &Server| {
            let second = room * usize::from(share(s)) / usize::from(WHOLE);
            match place {
                "panel-left" => room - second,
                _ => second,
            }
        };
        // Until it says otherwise, its margin is that of the window it came from.
        assert_eq!(found(&s), 41 + 5, "{place}");
        let other = |s: &Server| {
            let mut windows = s.editor.session(A).unwrap().windows();
            windows.find(|other| other.id != window).unwrap().id
        };
        let help = other(&s);
        let says = |s: &mut Server, columns, margin| {
            s.send(Event::Columns {
                session: A,
                window: help,
                columns,
                margin,
            })
        };
        says(&mut s, 46, 2);
        assert_eq!(found(&s), 41 + 2, "{place}");
        // That is counted once, and is what balancing goes back to.
        says(&mut s, 41, 3);
        s.run("C-x +");
        assert_eq!(found(&s), 41 + 2, "{place}");
        // Without a width said it has the usual share.
        let mut s = server(21);
        rule(&mut s, &rules);
        s.run("C-h f u n d o RET");
        let usual = match place {
            "split-right" => 5_000,
            "panel-left" => 7_500,
            "panel-right" => 2_500,
            _ => 3_000,
        };
        assert_eq!(share(&s), usual, "{place}");
    }
}

#[test]
fn a_size_that_is_none_of_these_is_refused() {
    let mut s = server(21);
    for size in [
        "0.5",
        "120",
        "(list 'rows 3)",
        "(list 'lines 0)",
        "(list 'lines 3 'lines 4)",
        "(list 'lines 3 'columns)",
    ] {
        let code = format!(
            r#"(display-rule! "help" (list "name" "*help*") (list "split-below") {size} #f)"#
        );
        assert!(s.eval(&code).is_err(), "{size}");
    }
}

#[test]
fn a_panel_pops_out_and_docks_back_as_it_was() {
    let mut s = panelled(21, "bottom");
    // Made taller than it was, which it stays.
    s.run("C-x o C-u 2 C-x ^");
    let before = shown(&s);
    let panel = s.editor.session(A).unwrap().window().id;
    s.run("C-x w u");
    let state = s.editor.session(A).unwrap();
    assert_eq!(state.floating().map(|(window, _)| window), Some(panel));
    assert_eq!(state.edge_of(panel), None);
    s.heard();
    s.run("C-x w u");
    assert_eq!(s.heard(), ["This popup floats already"]);
    // At an edge it is still a popup, which is put away and brought back there.
    s.run("C-x w L");
    let at_right = |s: &Server| {
        let state = s.editor.session(A).unwrap();
        let split = matches!(
            state.layout(),
            Layout::Split {
                divide: Divide::Right,
                ..
            }
        );
        state.floating().is_none() && state.popup().is_some() && split
    };
    assert!(at_right(&s));
    s.run("C-x w p C-x w p");
    assert!(at_right(&s));
    s.run("C-x w d");
    assert_eq!(shown(&s), before);
    let state = s.editor.session(A).unwrap();
    assert_eq!(state.popup(), None);
    let edge = state.edge_of(state.window().id);
    assert_eq!(edge, Some(Edge::Bottom));
    // Balancing still knows the size it was made with.
    s.run("C-x +");
    assert_ne!(shown(&s), before);
    s.heard();
    s.run("C-x w d");
    assert_eq!(s.heard(), ["No popup is up"]);
}

#[test]
fn with_no_popup_up_a_window_moves_to_an_edge_of_the_others() {
    let mut s = server(41);
    // Two side by side, and one below the second: the focus is on the third.
    s.run("C-x 3 C-x o C-x 2 C-x o");
    let third = s.editor.session(A).unwrap().window().id;
    // To the bottom, under the whole of the others.
    s.run("C-x w J");
    let state = s.editor.session(A).unwrap();
    let Layout::Split {
        divide: Divide::Below,
        second,
        ..
    } = state.layout()
    else {
        panic!("{:?}", state.layout())
    };
    assert_eq!(*second, Layout::Window(third));
    // Then to the left, beside the whole of them.
    s.run("C-x w H");
    let state = s.editor.session(A).unwrap();
    let Layout::Split {
        divide: Divide::Right,
        first,
        ..
    } = state.layout()
    else {
        panic!("{:?}", state.layout())
    };
    assert_eq!(*first, Layout::Window(third));
    assert_eq!(state.window().id, third);
    // The only window has nowhere to go, and says nothing.
    s.run("C-x 1");
    s.heard();
    s.run("C-x w L");
    assert!(s.heard().is_empty());
}

#[test]
fn a_window_pops_out_and_docks_back_among_the_others() {
    let mut s = server(41);
    // One above two side by side, the keyboard in each in turn.
    s.run("C-x 2 C-x o C-x 3");
    for turn in 0..3 {
        let before = s.editor.session(A).unwrap().layout();
        let window = s.editor.session(A).unwrap().window().id;
        s.run("C-x w u");
        let state = s.editor.session(A).unwrap();
        assert_eq!(state.popup(), Some(window), "{turn}");
        assert_eq!(state.layout().windows().len(), 2, "{turn}");
        s.run("C-x w d");
        let state = s.editor.session(A).unwrap();
        assert_eq!(state.layout(), before, "{turn}");
        assert_eq!(state.window().id, window, "{turn}");
        assert_eq!(state.popup(), None, "{turn}");
        s.run("C-x o");
    }
    // Put away, the keyboard is with a neighbour, and the popup comes back.
    s.run("C-x w u C-x w p");
    assert_eq!(s.editor.session(A).unwrap().windows().count(), 2);
    s.run("C-x w p C-x w d");
    assert_eq!(s.editor.session(A).unwrap().layout().windows().len(), 3);
    // With two, the other one is left, and gets the keyboard once it is put away.
    s.run("C-x 1 C-x 2");
    let (window, other) = match &*s.editor.session(A).unwrap().layout().windows() {
        &[window, other] => (window, other),
        windows => panic!("{windows:?}"),
    };
    s.run("C-x w u");
    let state = s.editor.session(A).unwrap();
    assert_eq!(state.popup(), Some(window));
    assert_eq!(state.layout().windows(), [other]);
    s.run("C-x w p");
    assert_eq!(s.editor.session(A).unwrap().window().id, other);
}

#[test]
fn the_only_window_pops_out_leaving_what_it_showed_before() {
    let mut s = server(21);
    // With nothing shown before, it stays.
    s.run("C-x w u");
    assert_eq!(s.heard(), ["This is the only window"]);
    assert_eq!(shown(&s), [window("*scratch*", 21, true)]);
    // Help shown in it, it pops out and *scratch* comes back beneath.
    rule(&mut s, r#"(remove-display-rule! "help")"#);
    s.run("C-h b C-x w u");
    assert!(s.heard().is_empty());
    let state = s.editor.session(A).unwrap();
    let popup = state.popup().unwrap();
    assert_eq!(state.window().id, popup);
    assert_eq!(names(&s), ["*scratch*"]);
    assert_eq!(
        s.editor.buffer(state.window().buffer).unwrap().name(),
        "*help*"
    );
    // Docked, it is beside the window it left.
    s.run("C-x w d");
    assert_eq!(names(&s), ["*help*", "*scratch*"]);
    assert_eq!(s.editor.session(A).unwrap().popup(), None);
}

#[test]
fn one_popped_up_by_a_rule_is_moved_and_docked_as_a_panel() {
    let mut s = popping(21, "float");
    s.run("C-h f u n d o RET C-x w J");
    let popup = |s: &Server| {
        let state = s.editor.session(A).unwrap();
        (state.popup().is_some(), state.floating().is_some())
    };
    assert_eq!(popup(&s), (true, false));
    // Popped up by its rule again, it stays where it was moved to.
    s.run("C-x w p C-h f r e d o RET");
    assert_eq!(popup(&s), (true, false));
    s.run("C-x w d");
    let state = s.editor.session(A).unwrap();
    let panel = state.layout().windows()[1];
    assert_eq!(state.edge_of(panel), Some(Edge::Bottom));
    assert_eq!(popup(&s), (false, false));
    // Its rule shows it in the panel it has become, not in a second window.
    s.run("C-h f u n d o RET");
    assert_eq!(popup(&s), (false, false));
    assert_eq!(s.editor.session(A).unwrap().windows().count(), 2);
    // With a panel there, another cannot dock at that edge.
    s.run("C-x o C-x w u");
    assert_eq!(popup(&s), (true, true));
    assert_eq!(s.editor.session(A).unwrap().layout().windows().len(), 1);
}

#[test]
fn a_popup_does_not_dock_onto_another_panel() {
    let mut s = panelled(21, "bottom");
    rule(
        &mut s,
        r#"(display-rule! "messages" (list "name" "*messages*") (list "popup-float") #f #f)"#,
    );
    s.run("C-h e");
    s.heard();
    s.run("C-x w d");
    assert_eq!(s.heard(), ["There is a panel at that edge already"]);
    assert!(s.editor.session(A).unwrap().floating().is_some());
}
