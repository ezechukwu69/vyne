//! Display rules: where buffers are shown, whatever shows them.

mod common;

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
    assert_eq!(s.editor.display_rules().iter().count(), 1);
}
