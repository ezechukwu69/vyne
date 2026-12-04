//! Binding keys to commands given as themselves, as `(bind-key "C-/" undo)` does.

use crate::common;

use common::{A, Server};

#[test]
fn a_key_bound_to_a_command_runs_it() {
    let mut s = Server::new();
    s.enter(A, "ab");
    s.eval("(bind-key \"C-t\" backward-char) (bind-key \"C-o\" undo)")
        .unwrap();
    // A command of the core, and one written in Scheme.
    s.run("C-t");
    assert_eq!(s.selection(), [(1, 1)]);
    s.run("C-o");
    assert_eq!(s.text(), "");
    assert!(s.heard().is_empty());
}

#[test]
fn every_command_of_vynes_own_is_a_value_under_its_name() {
    let mut s = Server::new();
    let registry = s.editor.registry();
    let names: Vec<String> = registry
        .iter()
        .map(|command| command.name.clone())
        .collect();
    assert!(names.len() > 60);
    for name in names.iter().filter(|name| *name != "newline") {
        let same =
            format!("(unless (equal? (%name-of {name}) \"{name}\") (error \"another command\"))");
        assert_eq!(s.eval(&same), Ok(()), "{name}");
    }
}

#[test]
fn a_command_of_ones_own_is_bound_by_what_defining_it_returns() {
    let mut s = Server::new();
    let define = |text: &str| {
        format!(
            "(define shout (define-command \"shout\" \"test\" \"Say something.\" \"(shout cx)\"
               (lambda (cx) (message! cx \"{text}\"))))"
        )
    };
    s.eval(&define("one")).unwrap();
    s.eval("(bind-key \"C-t\" shout)").unwrap();
    s.run("C-t");
    assert_eq!(s.heard(), ["one"]);
    // Defined again, the same key runs the new procedure.
    s.eval(&define("two")).unwrap();
    s.run("C-t");
    assert_eq!(s.heard(), ["two"]);
}

#[test]
fn a_key_follows_a_command_that_is_defined_again() {
    let mut s = Server::new();
    s.eval("(bind-key \"C-t\" undo)").unwrap();
    s.define("undo", "(message! cx \"mine\")");
    s.run("C-t");
    assert_eq!(s.heard(), ["mine"]);
}

#[test]
fn a_helper_command_and_a_prompts_keymap_take_commands_too() {
    let mut s = Server::new();
    s.enter(A, "ab");
    s.eval(
        "(bind-key \"C-t\" (define-helper-command \"back\" \"backward-char\" \"test\"
           \"Move back.\" \"M-x back\" #t))",
    )
    .unwrap();
    s.run("C-t");
    assert_eq!(s.selection(), [(1, 1)]);
    s.eval("(bind-key-in \"minibuffer\" \"C-t\" minibuffer-next-candidate)")
        .unwrap();
    s.run("M-x");
    let selected = |s: &Server| s.editor.session(A).unwrap().prompt().unwrap().selected();
    assert_eq!(selected(&s), Some(0));
    s.run("C-t");
    assert_eq!(selected(&s), Some(1));
}

#[test]
fn the_example_on_the_users_page_works() {
    let page = include_str!("../../../docs/site/scheme.md");
    let mut blocks = page
        .split("```scheme\n")
        .skip(1)
        .map(|rest| rest.split("```").next().expect("a block"));
    let example = blocks
        .find(|block| block.contains("greet-all"))
        .expect("the page shows binding a command of one's own");
    let mut s = Server::new();
    s.eval(example).unwrap();
    s.run("C-c g");
    assert_eq!(s.heard(), ["Hello, all"]);
}

#[test]
fn what_is_not_a_command_cannot_be_bound() {
    let mut s = Server::new();
    // Scheme's own newline, a procedure that is not a command, and a number.
    for value in ["newline", "(lambda (cx) #f)", "message!", "7"] {
        for bind in [
            format!("(bind-key \"M-z\" {value})"),
            format!("(bind-key-in \"minibuffer\" \"M-z\" {value})"),
        ] {
            let error = s.eval(&bind).expect_err(&bind);
            assert!(error.contains("a command's name"), "{bind}: {error}");
        }
    }
    s.enter(A, "ab");
    s.heard();
    s.run("M-z");
    assert_eq!(s.text(), "ab");
    // The name still binds the command Scheme's procedure is not.
    s.eval("(bind-key \"M-z\" \"newline\")").unwrap();
    s.run("M-z");
    assert_eq!(s.text(), "ab\n");
}
