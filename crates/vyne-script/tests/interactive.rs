//! Commands that ask for their arguments, as `interactive.scm` gives them.

use crate::common;

use common::*;

const GREET: &str = "(define (greeting cx name times colour)
  (message! cx (string-append name \" \" (to-string (* 2 times)) \" \" colour)))
(define-interactive \"greet\" \"user\" \"Greet someone.\" \"M-x greet RET\"
  (list (read-text \"Name: \")
        (read-number \"Times: \")
        (read-choice \"Colour: \" (list \"red\" \"blue\")))
  greeting)";

fn asked(s: &Server) -> Option<String> {
    let prompt = s.editor.session(A).unwrap().prompt();
    prompt.map(|prompt| prompt.label().to_owned())
}

#[test]
fn arguments_are_asked_for_in_turn() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    s.run("M-x g r e e t RET");
    assert_eq!(asked(&s).unwrap(), "Name: ");
    s.run("A d a RET");
    assert_eq!(asked(&s).unwrap(), "Times: ");
    // What is not a number is asked for again.
    s.heard();
    s.run("x RET");
    assert_eq!(s.heard(), ["Not a number: x"]);
    assert_eq!(asked(&s).unwrap(), "Times: ");
    s.run("2 1 RET");
    assert_eq!(asked(&s).unwrap(), "Colour: ");
    s.run("b l RET");
    assert_eq!(asked(&s), None);
    assert_eq!(s.heard(), ["Ada 42 blue"]);
}

#[test]
fn buffers_and_files_are_asked_for_and_c_g_gives_up() {
    let mut s = Server::new();
    s.eval(
        "(define-interactive \"both\" \"user\" \"Name a buffer and a file.\" \"M-x both RET\"
           (list (read-buffer \"Buffer: \") (read-file \"File: \"))
           (lambda (cx buffer file) (message! cx (string-append buffer \" \" file))))
         (bind-key \"C-c 8\" \"both\")",
    )
    .unwrap();
    s.run("C-c 8");
    assert_eq!(asked(&s).unwrap(), "Buffer: ");
    s.run("s c r RET");
    assert_eq!(asked(&s).unwrap(), "File: ");
    s.run("C-g");
    assert_eq!(asked(&s), None);
    s.run("C-c 8 RET");
    assert_eq!(asked(&s).unwrap(), "File: ");
}

#[test]
fn only_declared_commands_are_offered_and_they_can_be_declared_again() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    // Nor are the keys of a prompt, even those written in Scheme.
    s.run("M-x m i n i b u f f e r");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    assert_eq!(prompt.matches(), 0);
    s.run("C-g");
    // The function itself is not offered.
    s.run("M-x g r e e t i n g");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    assert_eq!(prompt.matches(), 0);
    s.run("C-g");
    s.eval(
        "(define-interactive \"greet\" \"user\" \"Greet.\" \"M-x greet RET\" (list)
           (lambda (cx) (message! cx \"again\")))",
    )
    .unwrap();
    s.heard();
    s.run("M-x g r e e t RET");
    assert_eq!(s.heard(), ["again"]);
    let refused = s.eval(
        "(define-interactive \"bad\" \"user\" \"Bad.\" \"M-x bad RET\" (list \"Name: \")
           (lambda (cx name) name))",
    );
    assert!(refused.unwrap_err().contains("needs readers"));
}

fn input(s: &Server) -> String {
    s.editor.session(A).unwrap().prompt().unwrap().input()
}

#[test]
fn earlier_answers_are_recalled_in_a_prompt() {
    let mut s = Server::new();
    s.run("M-x f o r w a r d - c h a r RET");
    s.run("M-x b a c k w a r d - c h a r RET");
    s.heard();
    s.run("M-x z M-p");
    assert_eq!(input(&s), "backward-char");
    s.run("M-p");
    assert_eq!(input(&s), "forward-char");
    s.run("M-p");
    assert_eq!(s.heard(), ["No older answer"]);
    s.run("M-n M-n");
    assert_eq!(input(&s), "z");
    s.run("M-n");
    assert_eq!(s.heard(), ["No newer answer"]);
    // Another command's prompt has its own.
    s.run("C-g C-x b M-p");
    assert_eq!(input(&s), "");
    // The recalled answer can be edited and given again.
    s.run("C-g M-x M-p M-p DEL r RET");
    assert_eq!(
        s.editor.session(A).unwrap().prompt().map(|p| p.input()),
        None
    );
}

#[test]
fn one_form_defines_a_function_and_documents_it() {
    let mut s = Server::new();
    s.eval(
        "(define-documented (greeting name)
           \"user\" \"Return a greeting.\" \"(greeting \\\"Ada\\\")\"
           (string-append \"Hello, \" name))
         (define (greet) (greeting \"you\"))",
    )
    .unwrap();
    s.run("C-h f g r e e t i n g RET");
    for part in [
        "(greeting name)",
        "Return a greeting.",
        "(greeting \"Ada\")",
    ] {
        assert!(s.text().contains(part), "{part}: {}", s.text());
    }
    // Defined again, it changes what calls it.
    s.eval(
        "(define-documented (greeting name) \"user\" \"Say hi.\" \"(greeting \\\"A\\\")\"
           (string-append \"Hi, \" name))
         (unless (equal? (greet) \"Hi, you\") (error (greet)))",
    )
    .unwrap();
    let refused = s.eval("(define-documented (bare) \"user\" \"No example.\" 1)");
    assert!(refused.unwrap_err().contains("an example"));
}

#[test]
fn a_function_may_have_the_name_of_one_of_steels() {
    let mut s = Server::new();
    // Steel refuses to assign this one, which a definition must then not do.
    for said in ["first", "second"] {
        s.eval(&format!(r#"(define (round) "{said}")"#)).unwrap();
        s.eval(&format!(
            r#"(unless (equal? (round) "{said}") (error (round)))"#
        ))
        .unwrap();
    }
}

#[test]
fn other_buffers_are_read_and_searched() {
    let mut s = Server::new();
    s.open(A, "/notes", "one 22 Two two\n");
    s.open(A, "/other", "");
    s.eval(
        "(define-command \"look\" \"user\" \"Look elsewhere.\" \"M-x look RET\"
           (lambda (cx)
             (define id (buffer-id cx \"notes\"))
             (define digits (search-regexp cx id \"[0-9]+\" 0))
             (message! cx (to-string
                            (list (buffer-size-of cx id)
                                  (search-text cx id \"two\" 0)
                                  digits
                                  (apply (lambda (a b) (buffer-substring-of cx id a b)) digits)
                                  (search-text cx id \"three\" 0)
                                  (buffer-size-of cx 999))))))",
    )
    .unwrap();
    s.heard();
    s.run("M-x l o o k RET");
    assert_eq!(s.heard(), ["(15 (11 14) (4 6) \"22\" #false #false)"]);
}

#[test]
fn another_buffer_is_made_read_only_with_a_mode() {
    let mut s = Server::new();
    s.open(A, "/notes", "one\n");
    s.open(A, "/other", "");
    s.eval(
        "(define-command \"lock\" \"user\" \"Lock another.\" \"M-x lock RET\"
           (lambda (cx)
             (set-buffer-state-of! cx (buffer-id cx \"notes\") #t \"text-mode\")))
         (define-command \"say\" \"user\" \"Say.\" \"M-x say RET\"
           (lambda (cx)
             (define id (buffer-id cx \"notes\"))
             (message! cx (to-string (list (buffer-read-only? cx id) (buffer-major-mode cx id))))))",
    )
    .unwrap();
    s.heard();
    s.run("M-x l o c k RET");
    s.run("M-x s a y RET");
    assert_eq!(s.heard(), ["(#true \"text-mode\")"]);
}
