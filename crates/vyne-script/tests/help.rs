//! Help, as `help.scm` gives it.

mod common;

use common::*;

fn shown(s: &Server) -> String {
    let window = s.editor.session(A).unwrap().window();
    s.editor.buffer(window.buffer).unwrap().name().to_owned()
}

/// The first line of what the window shows.
fn heading(s: &Server) -> String {
    s.text().lines().next().unwrap_or_default().to_owned()
}

#[test]
fn a_key_is_described_instead_of_run() {
    let mut s = Server::new();
    s.run("C-h k");
    assert_eq!(s.heard(), ["Describe key: "]);
    s.run("C-x C-f");
    assert_eq!(shown(&s), "*help*");
    assert_eq!(heading(&s), "C-x C-f runs find-file.");
    assert!(s.editor.session(A).unwrap().prompt().is_none());
    s.run("q");
    assert_eq!(shown(&s), "*scratch*");
    // C-g gives up, and the next key does what it always does.
    s.run("C-h k C-g");
    s.run("a");
    assert_eq!(s.text(), "a");
    s.heard();
    s.run("C-h k C-c C-z");
    assert!(s.heard().contains(&"C-c C-z is undefined".to_owned()));
}

#[test]
fn pages_are_followed_and_gone_back_through() {
    let mut s = Server::new();
    s.run("C-h x u n d o RET");
    assert_eq!(heading(&s), "undo is a command (editing).");
    s.run("C-h f r e p l a c e ! RET");
    assert_eq!(heading(&s), "replace! is a function (editing).");
    s.run("l");
    assert_eq!(heading(&s), "undo is a command (editing).");
    s.run("r");
    assert_eq!(heading(&s), "replace! is a function (editing).");
    // The cursor is on the name, which RET describes.
    s.run("l RET");
    assert_eq!(heading(&s), "undo is a command (editing).");
    // Help cannot be typed in.
    s.heard();
    s.enter(A, "x");
    assert_eq!(heading(&s), "undo is a command (editing).");
    s.run("q");
    assert_eq!(shown(&s), "*scratch*");
}

#[test]
fn users_commands_and_functions_are_described() {
    let mut s = Server::new();
    s.eval(
        "(define (greeting) \"Hello\")
         (define-command \"greet\" \"user\" \"Say hello.\" \"M-x greet RET\"
           (lambda (cx) (message! cx (greeting))))",
    )
    .unwrap();
    s.run("C-h f g r e e t RET");
    assert!(
        s.text().contains("greet is a command (user)."),
        "{}",
        s.text()
    );
    assert!(s.text().contains("Say hello."), "{}", s.text());
    // A function made with define alone is said to have no description.
    s.run("q");
    s.enter(A, "(greeting)");
    s.run("C-b C-h .");
    assert_eq!(heading(&s), "greeting has no description.");
    s.eval("(%document! \"greeting\" \"user\" \"\" \"Return what to greet with.\" \"(greeting)\")")
        .unwrap();
    s.run("q C-h .");
    assert_eq!(heading(&s), "greeting is a function (user).");
}

#[test]
fn bindings_modes_settings_and_apropos_are_listed() {
    let mut s = Server::new();
    s.run("C-h m");
    assert!(s.text().contains("scheme-mode"), "{}", s.text());
    // Keys are those in effect where help was asked for.
    s.run("q C-h b");
    assert!(
        s.text().contains("C-c C-c        eval-buffer"),
        "{}",
        s.text()
    );
    s.run("C-h v f o n t - s i z e RET");
    assert!(
        s.text().contains("(set-setting! \"font-size\" 14)"),
        "{}",
        s.text()
    );
    s.run("C-h a R E C O V E R RET");
    assert!(s.text().contains("recover-this-file"), "{}", s.text());
    assert!(s.text().lines().all(|line| line.chars().count() <= 90));
}

#[test]
fn lists_show_no_help_until_an_entry_is_chosen() {
    let mut s = Server::new();
    for keys in ["M-x", "C-h f", "C-h x", "C-h v"] {
        s.run(keys);
        for _ in 0..2 {
            let prompt = s.editor.session(A).unwrap().prompt().expect("a prompt");
            let beside = prompt.candidates_from(0);
            let beside: Vec<&str> = (beside.map(|candidate| candidate.preview.as_str()))
                .filter(|preview| !preview.is_empty())
                .collect();
            assert_eq!(beside, Vec::<&str>::new(), "{keys}");
            s.run("C-n");
        }
        s.run("C-g");
    }
    // Looking at them opens no help.
    assert_eq!(shown(&s), "*scratch*");
    // Choosing one does, with its example.
    s.run("C-h f u n d o RET");
    assert_eq!(shown(&s), "*help*");
    assert!(s.text().contains("Example"), "{}", s.text());
}

/// The linked words of the page shown.
fn links(s: &Server) -> Vec<String> {
    let window = s.editor.session(A).unwrap().window();
    let text = s.text();
    let open = s.editor.buffer(window.buffer).unwrap();
    open.links()
        .iter()
        .map(|link| text[link.clone()].to_owned())
        .collect()
}

#[test]
fn names_are_links_and_their_source_is_shown() {
    let mut s = Server::new();
    s.run("C-h x u n d o RET");
    assert_eq!(links(&s), ["undo"]);
    s.run("C-h a r e d o RET");
    assert!(
        links(&s).contains(&"undo-redo".to_owned()),
        "{:?}",
        links(&s)
    );
    s.run("C-h b");
    assert!(links(&s).contains(&"find-file".to_owned()));
    assert!(!s.text().contains('\u{e000}'));
    // Of a command written in Scheme, from the page about it.
    s.run("C-h x k i l l - b u f f e r RET s");
    assert!(heading(&s).starts_with("kill-buffer is defined in Vyne's commands.scm"));
    assert!(s.text().contains("(define-command \"kill-buffer\""));
    s.run("l");
    assert_eq!(heading(&s), "kill-buffer is a command (buffers).");
    // Of a helper written in Rust.
    s.run("C-h f r e p l a c e ! RET s");
    assert!(heading(&s).contains("context.rs"), "{}", heading(&s));
    // Of the user's own.
    s.eval("(define (twice n) (* 2 n))\n(%document! \"twice\" \"user\" \"n\" \"Double.\" \"(twice 1)\")")
        .unwrap();
    s.run("C-h f t w i c e RET s");
    assert_eq!(heading(&s), "twice is defined in your code, line 1:");
}

/// The name and line shown at A's cursor.
fn hint(s: &Server) -> Option<(String, String)> {
    let hint = s.editor.hint(A);
    hint.map(|(name, line)| (name.to_owned(), line.to_owned()))
}

#[test]
fn the_call_being_typed_is_documented_at_the_cursor() {
    let mut s = Server::new();
    s.take_reports();
    assert_eq!(hint(&s), None);
    s.enter(A, "(replace! cx (buffer-size cx) ");
    let (name, line) = hint(&s).expect("a hint");
    assert_eq!(name, "replace!");
    assert_eq!(
        line,
        "(replace! cx start end text): Replace the text between two positions."
    );
    s.run("C-c C-d");
    assert_eq!(heading(&s), "replace! is a function (editing).");
    s.run("q");
    // A user's own function and a source of another mode's.
    s.eval(
        "(define-documented (twice n) \"user\" \"Double it. Or so.\" \"(twice 1)\" (* 2 n))
         (documentation-source! \"text-mode\" (list (list \"see\" \"see: look\")))",
    )
    .unwrap();
    s.enter(A, "(twice ");
    assert_eq!(hint(&s).unwrap().1, "(twice n): Double it.");
    s.open(A, "/a.txt", "");
    s.enter(A, "(see ");
    assert_eq!(hint(&s).unwrap().1, "see: look");
    // It can be turned off.
    s.eval("(set-setting! \"documentation-at-cursor\" #f)")
        .unwrap();
    assert_eq!(hint(&s), None);
}

#[test]
fn every_setting_is_described() {
    let mut s = Server::new();
    s.eval(
        "(for-each (lambda (name)
                     (unless (setting-documentation name) (error name)))
                   (setting-names))",
    )
    .unwrap();
    s.run("C-h v f o n t - s i z e RET");
    assert!(
        s.text().contains("The size of the editor font"),
        "{}",
        s.text()
    );
}
