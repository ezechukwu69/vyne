//! Names, and values that are one of a few words, may be given as symbols.

use crate::common;

use common::*;
use vyne_core::*;

#[test]
fn a_symbol_does_wherever_a_name_is_taken() {
    let mut s = Server::new();
    // Each of these as a user would write it.
    for code in [
        "(set-setting! 'line-numbers 'relative)",
        "(unless (equal? (setting 'line-numbers) 'relative) (error \"not set\"))",
        "(define-setting 'my-setting 'low)",
        "(document-setting! 'my-setting \"Mine.\")",
        "(unless (equal? (setting-documentation 'my-setting) \"Mine.\") (error \"undocumented\"))",
        "(set-setting! 'my-setting \"high\")",
        "(set-setting-for! (list 'mode 'help-mode) 'line-numbers 'off)",
        "(unset-setting-for! (list 'mode 'help-mode) 'line-numbers)",
        "(set-setting-for! (list 'buffer \"*scratch*\") 'cursorline 'off)",
        "(define-face 'my-face 'foreground \"#ff0000\" 'weight \"600\")",
        "(set-face! 'my-face 'background \"#000000\")",
        "(font-lock! 'todo (list 'any) \"TODO\" 'my-face)",
        "(font-lock! 'fixme (list 'mode 'text-mode) \"FIXME\" 'my-face)",
        "(remove-font-lock! 'todo)",
        "(define-theme 'mine 'dark (list (list 'text 'foreground \"#ffffff\")))",
        "(set-setting! 'theme-dark 'mine)",
        "(display-rule! 'help (list 'name \"*help*\") (list 'split-below) 33 #f)",
        "(remove-display-rule! 'help)",
        "(bind-key \"C-c 9\" 'undo)",
        "(define-minor-mode 'quiet-mode \"Quiet\" \"Say less.\")",
        "(bind-key-in 'quiet-mode \"C-c q\" 'undo)",
        "(file-mode! \"*.conf\" 'text-mode)",
        "(define-command 'greet 'user \"Greet.\" \"C-c g\" (lambda (cx) (message! cx \"hi\")))",
        "(bind-key \"C-c g\" 'greet)",
    ] {
        s.eval(code)
            .unwrap_or_else(|error| panic!("{code}: {error}"));
    }
    assert_eq!(
        s.editor.style().setting("line-numbers"),
        Some(&Setting::Text("relative".to_owned()))
    );
    s.run("C-c g");
    assert_eq!(s.heard().pop().as_deref(), Some("hi"));
    // A command, a hook and a mode by symbol, from a command.
    s.eval(
        "(add-hook! 'quiet-mode-hook 'tell (lambda (cx) (message! cx \"quiet\")))
         (add-hook! 'my-hook 'tell (lambda (cx) (message! cx \"mine\")))",
    )
    .unwrap();
    s.define(
        "drive",
        "(begin (set-minor-mode! cx 'quiet-mode #t) (run-hooks! cx 'my-hook)
                (set-major-mode! cx 'text-mode) (run-command! cx 'greet))",
    );
    s.heard();
    s.run("M-x d r i v e RET");
    let heard = s.heard();
    for said in ["quiet", "mine", "hi"] {
        assert!(heard.contains(&said.to_owned()), "{said}: {heard:?}");
    }
    s.eval("(remove-hook! 'my-hook 'tell)").unwrap();
    s.run("M-x d r i v e RET");
    assert!(!s.heard().contains(&"mine".to_owned()));
}

#[test]
fn a_setting_that_holds_a_word_is_read_back_as_a_symbol() {
    let mut s = Server::new();
    s.eval(
        "(define (expect value)
           (unless (equal? (setting 'cursor-shape) value)
             (error \"it reads\" (setting 'cursor-shape))))
         (expect 'block)
         (set-setting! 'cursor-shape \"bar\")
         (expect 'bar)
         (set-setting! 'cursor-shape 'underline)
         (expect 'underline)
         ;; Text that is not a word stays a string, however it was given.
         (set-setting! 'font-family 'Menlo)
         (unless (equal? (setting 'font-family) \"Menlo\") (error \"not a string\"))",
    )
    .unwrap();
    s.run("C-h v c u r s o r - s h a p e RET");
    assert!(s.text().contains("'underline"), "{}", s.text());
}

#[test]
fn a_setting_of_the_users_defined_with_a_symbol_is_read_back_as_one() {
    let mut s = Server::new();
    s.eval(
        "(define-setting 'pace 'slow)
         (set-setting! 'pace \"quick\")
         (unless (equal? (setting 'pace) 'quick) (error \"not a symbol\"))
         (define-setting 'greeting \"hi\")
         (set-setting! 'greeting 'hello)
         (unless (equal? (setting 'greeting) \"hello\") (error \"not a string\"))",
    )
    .unwrap();
}
