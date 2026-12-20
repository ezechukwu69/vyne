//! `kill-buffer` and `save-some-buffers`, as `commands.scm` writes them.

use crate::common;

use common::*;
use vyne_core::*;

fn shown(s: &Server, session: SessionId) -> String {
    let window = s.editor.session(session).unwrap().window();
    s.editor.buffer(window.buffer).unwrap().name().to_owned()
}

fn names(s: &Server) -> Vec<String> {
    let buffers = s.editor.buffers();
    buffers.map(|(_, open)| open.name().to_owned()).collect()
}

/// The label of a session's prompt and its candidates.
fn asked(s: &Server, session: SessionId) -> Option<(String, Vec<String>)> {
    let prompt = s.editor.session(session)?.prompt()?;
    let candidates = prompt.candidates_from(0);
    let texts = candidates.map(|candidate| candidate.text.clone()).collect();
    Some((prompt.label().to_owned(), texts))
}

fn label(s: &Server) -> Option<String> {
    asked(s, A).map(|(label, _)| label)
}

/// Presses keys for a session and lets its commands finish.
fn keys(s: &mut Server, session: SessionId, keys: &str) {
    for key in Key::sequence(keys).unwrap() {
        s.send(Event::Key { session, key });
        s.settle();
    }
}

/// The writes asked for since last looked at, each with its path and text.
fn writes(s: &mut Server) -> Vec<(RequestId, String, String)> {
    s.asked
        .drain(..)
        .filter_map(|effect| match effect {
            Effect::WriteFile {
                request,
                path,
                snapshot,
                ..
            } => Some((
                request,
                path.display().to_string(),
                snapshot.text.to_string(),
            )),
            _ => None,
        })
        .collect()
}

fn paths(writes: &[(RequestId, String, String)]) -> Vec<&str> {
    writes.iter().map(|(_, path, _)| path.as_str()).collect()
}

fn written(s: &mut Server, request: RequestId) {
    let result = Ok(FileStamp::of(b"written"));
    s.send(Event::FileWritten { request, result });
}

/// The documented short answers, each followed by `RET`.
#[test]
fn short_answers_are_enough() {
    for (answer, stays, saved) in [("n", true, 0), ("y", false, 0), ("s a", true, 1)] {
        let mut s = changed(&["one"]);
        keys(&mut s, A, "C-x k RET");
        keys(&mut s, A, &format!("{answer} RET"));
        assert_eq!(names(&s).contains(&"one".to_owned()), stays, "{answer}");
        assert_eq!(writes(&mut s).len(), saved, "{answer}");
    }
}

/// A server whose session A has typed into each of these files, showing the last.
fn changed(files: &[&str]) -> Server {
    let mut s = Server::new();
    for file in files {
        s.open(A, &format!("/{file}"), "text");
        keys(&mut s, A, "x");
    }
    s.heard();
    s
}

#[test]
fn the_current_buffer_is_offered_first_and_killed_without_a_word() {
    let mut s = Server::new();
    s.open(A, "/one", "1");
    s.open(A, "/two", "2");
    s.open(B, "/two", "2");
    keys(&mut s, A, "C-x k");
    let (label, candidates) = asked(&s, A).unwrap();
    assert_eq!(label, "Kill buffer (default two): ");
    assert_eq!(candidates, ["two", "*scratch*", "*messages*", "one"]);
    keys(&mut s, A, "RET");
    assert_eq!(names(&s), ["*scratch*", "*messages*", "one"]);
    assert_eq!(shown(&s, A), "one");
    // B had shown only the scratch buffer before two, and goes back there.
    assert_eq!(shown(&s, B), "*scratch*");
    assert_eq!(
        s.said,
        [(
            B,
            "two was killed, so this window shows *scratch*".to_owned()
        )]
    );
}

#[test]
fn another_buffer_is_killed_by_name_and_the_window_stays() {
    let mut s = Server::new();
    s.open(A, "/one", "1");
    s.open(A, "/two", "2");
    keys(&mut s, A, "C-x k o n e RET");
    assert_eq!(names(&s), ["*scratch*", "*messages*", "two"]);
    assert_eq!(shown(&s, A), "two");
    assert!(s.heard().is_empty());
}

#[test]
fn unsaved_changes_to_a_file_are_asked_about() {
    let mut s = changed(&["one"]);
    keys(&mut s, A, "C-x k RET");
    let (question, candidates) = asked(&s, A).unwrap();
    assert_eq!(question, "Buffer one modified; kill anyway? ");
    assert_eq!(candidates, ["no", "yes", "save and then kill"]);
    // RET alone, and C-g, keep it.
    keys(&mut s, A, "RET");
    keys(&mut s, A, "C-x k RET C-g");
    assert!(asked(&s, A).is_none());
    assert_eq!(s.text(), "xtext");
    assert_eq!(s.heard(), ["Quit"]);
    keys(&mut s, A, "C-x k RET y e s RET");
    assert_eq!(names(&s), ["*scratch*", "*messages*"]);
    assert!(writes(&mut s).is_empty());
    assert!(s.heard().is_empty());
}

#[test]
fn a_buffer_is_saved_and_then_killed() {
    let mut s = changed(&["one"]);
    keys(&mut s, A, "C-x k RET s a v RET");
    let asked_for = writes(&mut s);
    assert_eq!(paths(&asked_for), ["/one"]);
    assert_eq!(asked_for[0].2, "xtext");
    assert_eq!(shown(&s, A), "one");
    written(&mut s, asked_for[0].0);
    assert_eq!(names(&s), ["*scratch*", "*messages*"]);
}

#[test]
fn what_another_user_typed_since_the_question_is_not_lost() {
    let mut s = changed(&["one"]);
    s.open(B, "/one", "");
    keys(&mut s, A, "C-x k RET");
    keys(&mut s, B, "z");
    s.heard();
    keys(&mut s, A, "y e s RET");
    assert_eq!(
        s.heard(),
        ["one has changed since you were asked, so it was not killed"]
    );
    assert_eq!(s.text(), "zxtext");
}

#[test]
fn a_question_is_about_the_buffer_it_named_and_no_later_one() {
    let mut s = changed(&["one"]);
    keys(&mut s, A, "C-x k RET");
    // The other user kills it, and opens another file of the same name.
    keys(&mut s, B, "C-x k o n e RET y e s RET");
    s.open(B, "/other/one", "new");
    keys(&mut s, B, "y");
    s.heard();
    keys(&mut s, A, "y e s RET");
    assert_eq!(s.heard(), ["That buffer has already been killed"]);
    assert_eq!(shown(&s, B), "one");

    // A name that went before it was chosen.
    keys(&mut s, A, "C-x k o n e");
    keys(&mut s, B, "C-x k RET y e s RET");
    s.heard();
    keys(&mut s, A, "RET");
    assert_eq!(s.heard(), ["No buffer named one"]);
}

#[test]
fn the_special_buffers() {
    let mut s = Server::new();
    keys(&mut s, A, "n o t e C-x k RET");
    // Nothing asks about a buffer without a file, and a new one takes its place.
    assert_eq!(shown(&s, A), "*scratch*");
    assert_eq!(s.text(), "");
    // The other user, who shared it, is told.
    let told = "*scratch* was killed, so this window shows a new one";
    assert_eq!(s.said, [(B, told.to_owned())]);
    s.said.clear();
    keys(&mut s, A, "C-x k * m e s RET");
    assert_eq!(s.heard(), ["*messages* cannot be killed"]);
    assert_eq!(names(&s), ["*messages*", "*scratch*"]);
}

#[test]
fn kill_buffer_in_a_prompt_is_refused() {
    let mut s = Server::new();
    keys(&mut s, A, "C-x b C-x k");
    assert_eq!(s.heard(), ["There is already a prompt"]);
    assert_eq!(label(&s).unwrap(), "Switch to buffer: ");
}

#[test]
fn with_nothing_to_save_that_is_said() {
    let mut s = Server::new();
    // Text in a buffer without a file is none of its business.
    keys(&mut s, A, "a C-x s");
    assert!(asked(&s, A).is_none());
    assert_eq!(s.heard(), ["(No files need saving)"]);
}

#[test]
fn each_unsaved_file_is_asked_about_in_turn() {
    let mut s = changed(&["one", "two", "three"]);
    keys(&mut s, A, "C-x s");
    let (question, candidates) = asked(&s, A).unwrap();
    assert_eq!(question, "Save file /one? ");
    assert_eq!(candidates, ["y", "n", "!", ".", "q", "v"]);
    keys(&mut s, A, "n RET");
    assert!(writes(&mut s).is_empty());
    assert_eq!(label(&s).unwrap(), "Save file /two? ");
    keys(&mut s, A, "y RET");
    assert_eq!(paths(&writes(&mut s)), ["/two"]);
    assert_eq!(label(&s).unwrap(), "Save file /three? ");
    keys(&mut s, A, "RET");
    assert_eq!(paths(&writes(&mut s)), ["/three"]);
    assert!(asked(&s, A).is_none());
    // The window was left where it was.
    assert_eq!(shown(&s, A), "three");
}

#[test]
fn saving_all_the_rest_one_only_or_none() {
    for (answers, saved) in [
        ("! RET", vec!["/one", "/two", "/three"]),
        ("n RET ! RET", vec!["/two", "/three"]),
        (". RET", vec!["/one"]),
        ("q RET", vec![]),
        ("y RET q RET", vec!["/one"]),
        ("C-g", vec![]),
    ] {
        let mut s = changed(&["one", "two", "three"]);
        keys(&mut s, A, "C-x s");
        keys(&mut s, A, answers);
        assert_eq!(paths(&writes(&mut s)), saved, "{answers}");
        assert!(asked(&s, A).is_none(), "{answers}");
    }
}

#[test]
fn a_buffer_to_be_saved_can_be_looked_at_first() {
    let mut s = changed(&["one", "two"]);
    s.eval(
        "(let ([show (display-buffer-function)])
           (set-display-buffer-function!
             (lambda (cx name)
               (message! cx (string-append \"showing \" name))
               (show cx name))))",
    )
    .unwrap();
    keys(&mut s, A, "C-x s v RET");
    assert_eq!(s.heard(), ["showing one"]);
    assert_eq!(shown(&s, A), "one");
    assert_eq!(label(&s).unwrap(), "Save file /one? ");
    keys(&mut s, A, "y RET n RET");
    assert_eq!(paths(&writes(&mut s)), ["/one"]);
}

#[test]
fn what_another_user_does_between_the_questions_is_seen() {
    let mut s = changed(&["one", "two", "three", "four"]);
    keys(&mut s, A, "C-x s");
    // The other user saves the one asked about and kills the next.
    s.open(B, "/one", "");
    keys(&mut s, B, "C-x C-s");
    let first = writes(&mut s);
    written(&mut s, first[0].0);
    keys(&mut s, B, "C-x k t w o RET y e s RET");
    // And has a question of their own, which does not disturb this one.
    keys(&mut s, B, "C-x s");
    assert_eq!(asked(&s, B).unwrap().0, "Save file /three? ");
    s.heard();
    keys(&mut s, A, "y RET");
    assert!(writes(&mut s).is_empty());
    assert!(s.heard().is_empty());
    assert_eq!(label(&s).unwrap(), "Save file /three? ");
    // Typing while asked is saved with the rest.
    s.open(B, "/never", "");
    keys(&mut s, B, "C-g C-x b t h r e e RET z");
    keys(&mut s, A, "! RET");
    let saved = writes(&mut s);
    assert_eq!(paths(&saved), ["/three", "/four"]);
    assert_eq!(saved[0].2, "zxtext");
}

#[test]
fn a_command_of_a_users_gets_back_what_its_question_kept() {
    let mut s = Server::new();
    s.command(
        "which",
        "C-t",
        "(if (prompt-answer cx)
             (message! cx (string-append (prompt-answer cx) \" \" (car (command-data cx))))
             (prompt-with-data! cx \"Sure? \" \"which\" (list \"yes\") (list (buffer-name cx))))",
    );
    s.open(B, "/two", "");
    keys(&mut s, A, "C-t");
    keys(&mut s, B, "C-t");
    keys(&mut s, B, "RET");
    keys(&mut s, A, "RET");
    assert_eq!(s.heard(), ["yes two", "yes *scratch*"]);
}

#[test]
fn scripts_can_ask_about_buffers() {
    let mut s = changed(&["one"]);
    s.command(
        "report",
        "C-t",
        "(let ([id (buffer-id cx \"one\")])
           (for-each (lambda (value) (message! cx (to-string value)))
             (list (buffer-name-of cx id) (buffer-file cx id) (buffer-modified? cx id)
                   (buffer-version cx id) (buffer-id cx \"none\") (buffer-name-of cx 999)
                   (buffer-modified? cx 999))))",
    );
    keys(&mut s, A, "C-t");
    assert_eq!(
        s.heard(),
        ["one", "/one", "#true", "1", "#false", "#false", "#false"]
    );
    s.command("wrong", "C-o", "(kill-buffer! cx 999)");
    keys(&mut s, A, "C-o");
    let heard = s.heard();
    assert!(
        heard[0].contains("there is no buffer numbered 999"),
        "{heard:?}"
    );
}

#[test]
fn alternate_buffer_toggles_between_two_buffers_without_files() {
    let mut s = Server::new();
    for (name, key) in [("one", "C-c 1"), ("two", "C-c 2")] {
        let code = format!(
            r#"(begin (set-buffer-text! cx "*{name}*" "{name}") (display-buffer cx "*{name}*"))"#
        );
        s.command(name, key, &code);
    }
    keys(&mut s, A, "C-c 1 C-c 2");
    assert_eq!(shown(&s, A), "*two*");
    let alternate = "M-x a l t e r n a t e - b u f f e r RET";
    keys(&mut s, A, alternate);
    assert_eq!(shown(&s, A), "*one*");
    keys(&mut s, A, alternate);
    assert_eq!(shown(&s, A), "*two*");
    keys(&mut s, A, "C-^");
    assert_eq!(shown(&s, A), "*one*");
}
