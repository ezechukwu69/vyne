//! `goto-line` and `write-file`, as their keys run them.

use crate::common;

use common::*;
use vyne_core::*;

/// Presses keys and waits for the session to wait for nothing, with files at the
/// paths `there`.
fn keys(s: &mut Server, session: SessionId, keys: &str, there: &[&str]) {
    s.there = there.iter().map(Into::into).collect();
    s.press(session, keys);
    s.settle();
}

fn cursor(s: &Server, session: SessionId) -> (usize, usize) {
    let window = s.editor.session(session).unwrap().window();
    let buffer = s.editor.buffer(window.buffer).unwrap().buffer();
    let primary = buffer.selection(window.view).unwrap().primary();
    (primary.anchor, primary.head)
}

fn label(s: &Server, session: SessionId) -> Option<(String, String)> {
    let prompt = s.editor.session(session).unwrap().prompt()?;
    Some((prompt.label().to_owned(), prompt.input()))
}

/// A file of five lines of three bytes each, the last without a line break.
const LINES: &str = "l1\nl2\nl3\nl4\nl5";

fn lines() -> Server {
    let mut s = Server::new();
    s.open(A, "/d/lines", LINES);
    s.open(B, "/d/lines", LINES);
    s.heard();
    s
}

#[test]
fn goto_line_moves_to_the_line_and_marks_where_the_cursor_was() {
    let mut s = lines();
    keys(&mut s, A, "C-f M-g g", &[]);
    assert_eq!(
        label(&s, A),
        Some(("Goto line: ".to_owned(), String::new()))
    );
    keys(&mut s, A, "3 RET", &[]);
    assert_eq!(label(&s, A), None);
    assert_eq!(cursor(&s, A), (6, 6));
    assert!(s.heard().is_empty());
    // The mark is where the cursor was, and moving does not select from it.
    keys(&mut s, A, "C-f", &[]);
    assert_eq!(cursor(&s, A), (7, 7));
    keys(&mut s, A, "C-x C-x", &[]);
    assert_eq!(cursor(&s, A), (7, 1));
    // The other session stays where it was.
    assert_eq!(cursor(&s, B), (0, 0));

    // The other key of the command.
    keys(&mut s, A, "C-g M-g M-g 2 RET", &[]);
    assert_eq!(cursor(&s, A), (3, 3));
}

#[test]
fn goto_line_goes_to_an_end_for_a_line_there_is_not() {
    for (typed, at) in [
        ("1", 0),
        ("0", 0),
        ("-7", 0),
        ("5", 12),
        ("6", 14),
        ("123456789012345678901234567890", 14),
        ("-123456789012345678901234567890", 0),
        (" 4 ", 9),
        ("+2", 3),
    ] {
        let mut s = lines();
        keys(&mut s, A, "C-f M-g g", &[]);
        s.enter(A, typed);
        keys(&mut s, A, "RET", &[]);
        assert_eq!(cursor(&s, A), (at, at), "{typed}");
        assert!(s.heard().is_empty(), "{typed}");
    }
    // After a final line break there is one more, empty, line.
    let mut s = Server::new();
    s.enter(A, "a\nb\n");
    keys(&mut s, A, "M-< M-g g 3 RET", &[]);
    assert_eq!(cursor(&s, A), (4, 4));
}

#[test]
fn goto_line_asks_again_for_what_is_not_a_whole_number() {
    for typed in ["", "x", "1.5", "2.0", "1/2", "1e1", "3 4", "-"] {
        let mut s = lines();
        keys(&mut s, A, "C-f M-g g", &[]);
        s.enter(A, typed);
        keys(&mut s, A, "RET", &[]);
        assert_eq!(s.heard(), ["Please enter a whole number"], "{typed}");
        assert_eq!(
            label(&s, A),
            Some(("Goto line: ".to_owned(), String::new())),
            "{typed}"
        );
        assert_eq!(cursor(&s, A), (1, 1), "{typed}");
        keys(&mut s, A, "C-g", &[]);
        s.heard();
        // Nothing was marked.
        keys(&mut s, A, "C-x C-x", &[]);
        assert_eq!(s.heard(), ["No mark is set in this buffer"], "{typed}");
    }
}

#[test]
fn goto_line_extends_a_selection_under_way() {
    let mut s = lines();
    keys(&mut s, A, "C-f C-SPC C-f M-g g 4 RET", &[]);
    assert_eq!(cursor(&s, A), (1, 9));
    // The mark has not moved, and selecting goes on.
    keys(&mut s, A, "C-f", &[]);
    assert_eq!(cursor(&s, A), (1, 10));
}

#[test]
fn goto_line_leaves_one_cursor() {
    let mut s = lines();
    let window = s.editor.session(A).unwrap().window();
    let (view, buffer) = (window.view, window.buffer);
    let version = s.editor.buffer(buffer).unwrap().buffer().version();
    let ranges = vec![SelectionRange::cursor(1), SelectionRange::cursor(4)];
    let transaction = Transaction {
        view: Some(view),
        selection: Selection::new(ranges, 1),
        ..Transaction::new(version, ChangeSet::default(), Origin::user(0))
    };
    s.send(Event::Edit {
        buffer,
        transaction,
    });
    keys(&mut s, A, "M-g g 5 RET", &[]);
    assert_eq!(s.selection(), [(12, 12)]);
    keys(&mut s, A, "C-x C-x", &[]);
    assert_eq!(cursor(&s, A), (12, 4));
}

#[test]
fn goto_line_brings_the_window_along_and_counts_the_text_as_it_is() {
    let mut s = lines();
    let viewport = Event::Viewport {
        session: A,
        rows: 2,
    };
    s.send(viewport);
    keys(&mut s, A, "M-g g 5 RET", &[]);
    assert_eq!(s.editor.first_line(A), Some(3));
    keys(&mut s, A, "M-g g 2 RET", &[]);
    assert_eq!(s.editor.first_line(A), Some(1));
    // The other session puts a line first while A is being asked.
    keys(&mut s, A, "M-g g", &[]);
    keys(&mut s, B, "n e w RET", &[]);
    keys(&mut s, A, "2 RET", &[]);
    assert_eq!(cursor(&s, A), (4, 4));
    assert_eq!(cursor(&s, B), (4, 4));
}

#[test]
fn goto_line_keeps_the_marks_before_it_to_go_back_to() {
    let mut s = lines();
    keys(&mut s, A, "C-f M-g g 3 RET M-g g 5 RET", &[]);
    assert_eq!(cursor(&s, A), (12, 12));
    keys(&mut s, A, "C-u C-SPC", &[]);
    assert_eq!(cursor(&s, A), (6, 6));
    keys(&mut s, A, "C-u C-SPC", &[]);
    assert_eq!(cursor(&s, A), (1, 1));
}

#[test]
fn goto_line_takes_a_numeric_argument_as_the_line() {
    for (typed, at) in [("C-u 3", 6), ("M-4", 9), ("C-u 0", 0), ("C-u -", 0)] {
        let mut s = lines();
        keys(&mut s, A, "C-f", &[]);
        keys(&mut s, A, typed, &[]);
        keys(&mut s, A, "M-g g", &[]);
        assert_eq!(label(&s, A), None, "{typed}");
        assert_eq!(cursor(&s, A), (at, at), "{typed}");
        assert!(s.heard().is_empty(), "{typed}");
        keys(&mut s, A, "C-x C-x", &[]);
        assert_eq!(cursor(&s, A), (at, 1), "{typed}");
    }
    // A bare C-u asks as usual, and what is typed is the line.
    let mut s = lines();
    keys(&mut s, A, "C-u M-g g", &[]);
    assert!(label(&s, A).is_some());
    keys(&mut s, A, "3 RET", &[]);
    assert_eq!(cursor(&s, A), (6, 6));
}

/// The one write asked for, as its request, path, expectation and text.
fn write(s: &mut Server) -> (RequestId, String, Expect, String) {
    let mut found: Vec<_> = std::mem::take(&mut s.asked)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::WriteFile {
                request,
                path,
                snapshot,
                expect,
                ..
            } => Some((
                request,
                path.to_str().unwrap().to_owned(),
                expect,
                snapshot.text.to_string(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

fn no_write(s: &Server) -> bool {
    !s.asked
        .iter()
        .any(|effect| matches!(effect, Effect::WriteFile { .. }))
}

fn written(s: &mut Server, request: RequestId) {
    let result = Ok(FileStamp::of(b"written"));
    s.send(Event::FileWritten { request, result });
}

fn name(s: &Server, session: SessionId) -> (String, Option<String>) {
    let window = s.editor.session(session).unwrap().window();
    let open = s.editor.buffer(window.buffer).unwrap();
    let path = open.path().map(|path| path.to_str().unwrap().to_owned());
    (open.name().to_owned(), path)
}

#[test]
fn write_file_writes_to_the_path_entered_and_visits_it() {
    let mut s = lines();
    keys(&mut s, A, "C-x C-w", &[]);
    let asked = ("Write file: ".to_owned(), "/d/".to_owned());
    assert_eq!(label(&s, A), Some(asked));
    keys(&mut s, A, "c o p y RET", &[]);
    let (request, path, expect, text) = write(&mut s);
    assert_eq!((path.as_str(), expect), ("/d/copy", Expect::Absent));
    assert_eq!(text, LINES);
    written(&mut s, request);
    assert_eq!(s.heard(), ["Wrote /d/copy"]);
    let moved = ("copy".to_owned(), Some("/d/copy".to_owned()));
    assert_eq!(name(&s, A), moved);
    // The other session shows the same buffer, and saves to the new file.
    assert_eq!(name(&s, B), moved);
    keys(&mut s, B, "! C-x C-s", &[]);
    assert_eq!(write(&mut s).1, "/d/copy");
}

#[test]
fn write_file_asks_before_replacing_a_file() {
    let mut s = lines();
    let there = ["/d/there"];
    let question = (
        "File /d/there exists; overwrite? ".to_owned(),
        String::new(),
    );
    // RET alone says no, as do the word and quitting.
    for (answer, said) in [
        ("RET", "Not written"),
        ("n o RET", "Not written"),
        ("C-g", "Quit"),
    ] {
        keys(&mut s, A, "C-x C-w t h e r e RET", &there);
        assert_eq!(label(&s, A), Some(question.clone()), "{answer}");
        assert!(no_write(&s));
        keys(&mut s, A, answer, &there);
        assert_eq!(s.heard(), [said], "{answer}");
        assert_eq!(label(&s, A), None);
        assert!(no_write(&s));
        assert_eq!(name(&s, A).0, "lines");
    }
    keys(&mut s, A, "C-x C-w t h e r e RET y RET", &there);
    let (request, path, expect, _) = write(&mut s);
    assert_eq!((path.as_str(), expect), ("/d/there", Expect::Anything));
    written(&mut s, request);
    assert_eq!(name(&s, A).0, "there");
}

#[test]
fn write_file_does_not_take_another_buffers_file() {
    let mut s = lines();
    s.open(B, "/d/theirs", "theirs");
    s.heard();
    keys(&mut s, A, "C-x C-w t h e i r s RET", &["/d/theirs"]);
    assert_eq!(
        s.heard(),
        ["Buffer theirs is visiting /d/theirs, so nothing was written there"]
    );
    assert_eq!(label(&s, A), None);
    assert!(no_write(&s));
}

#[test]
fn write_file_answers_only_for_the_buffer_asked_about() {
    let mut s = lines();
    keys(&mut s, A, "C-x C-w t h e r e RET", &["/d/there"]);
    s.open(A, "/d/other", "");
    s.heard();
    keys(&mut s, A, "y RET", &["/d/there"]);
    assert_eq!(
        s.heard(),
        ["Not written: this is not the buffer that was asked about"]
    );
    assert!(no_write(&s));
}

#[test]
fn write_file_into_a_directory_keeps_the_name() {
    let mut s = lines();
    keys(&mut s, A, "C-x C-w C-a C-k", &[]);
    s.enter(A, "/e/");
    keys(&mut s, A, "M-RET", &[]);
    assert_eq!(write(&mut s).1, "/e/lines");

    // A buffer with no file gives its own name.
    let mut s = Server::new();
    s.enter(A, "notes");
    keys(&mut s, A, "C-x C-w", &[]);
    assert_eq!(label(&s, A).unwrap().1, "/");
    s.enter(A, "e/");
    keys(&mut s, A, "M-RET", &[]);
    let (request, path, ..) = write(&mut s);
    assert_eq!(path, "/e/*scratch*");
    written(&mut s, request);
}

#[test]
fn write_file_gives_scratch_a_file_and_can_be_run_by_name() {
    let mut s = Server::new();
    s.enter(A, "notes");
    keys(&mut s, A, "M-x w r i t e - f i l e RET", &[]);
    assert_eq!(label(&s, A).unwrap().0, "Write file: ");
    keys(&mut s, A, "n o t e s RET", &[]);
    let (request, path, expect, text) = write(&mut s);
    assert_eq!((path.as_str(), expect), ("/notes", Expect::Absent));
    assert_eq!(text, "notes");
    written(&mut s, request);
    assert_eq!(name(&s, A).0, "notes");
    keys(&mut s, A, "C-x b * s c r a t c h * RET", &[]);
    assert_eq!(name(&s, A), ("*scratch*".to_owned(), None));
    assert_eq!(s.text(), "");
}

#[test]
fn write_file_refuses_the_messages_and_a_relative_path() {
    let mut s = Server::new();
    keys(&mut s, A, "C-h e C-x C-w l o g RET", &[]);
    assert_eq!(
        s.heard(),
        ["*messages* is read-only and cannot be made to visit a file"]
    );
    assert!(no_write(&s));
    keys(&mut s, A, "C-x C-w C-a C-k n o RET", &[]);
    let heard = s.heard();
    assert!(heard[0].contains("no is not an absolute path"), "{heard:?}");
}
