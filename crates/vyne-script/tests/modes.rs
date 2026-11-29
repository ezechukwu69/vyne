//! Modes, their keys and their hooks, as Scheme declares them.

mod common;

use common::*;
use vyne_core::*;

/// Opens a file for A as a server would, so that what the core asks for on the way,
/// such as hooks, is carried out.
fn visit(s: &mut Server, path: &str, contents: &str) {
    s.asked.clear();
    s.send(Event::OpenFile {
        session: A,
        path: path.into(),
    });
    let request = s.asked.iter().find_map(|effect| match effect {
        Effect::ReadFile { request, .. } => Some(*request),
        _ => None,
    });
    // A file already open is only shown.
    let Some(request) = request else { return };
    let (text, format) = decode(contents.as_bytes()).unwrap();
    s.send(Event::FileRead {
        request,
        result: Ok(Loaded {
            path: path.into(),
            recovery: None,
            file: Some(LoadedFile {
                text,
                format,
                stamp: FileStamp::of(contents.as_bytes()),
            }),
        }),
    });
}

/// A server with a command on `C-t` in each of these keymaps that says its name.
fn with_keys(keymaps: &[&str]) -> Server {
    let mut s = Server::new();
    for keymap in keymaps {
        s.eval(&format!(
            "(define-command \"in-{keymap}\" \"test\" \"A command of a test.\" \"C-t\"
               (lambda (cx) (message! cx \"{keymap}\")))
             (bind-key-in \"{keymap}\" \"C-t\" \"in-{keymap}\")"
        ))
        .unwrap();
    }
    s.command("global", "C-t", "(message! cx \"global\")");
    s
}

fn said(s: &mut Server, keys: &str) -> Vec<String> {
    s.run(keys);
    s.heard()
}

fn modes(s: &Server) -> Vec<String> {
    let window = s.editor.session(A).unwrap().window();
    let modes = s.editor.buffer(window.buffer).unwrap().modes();
    modes.layers().map(str::to_owned).collect()
}

#[test]
fn a_file_s_name_chooses_its_mode() {
    let mut s = Server::new();
    assert_eq!(modes(&s), ["scheme-mode"]);
    for (path, mode) in [
        ("/a.rs", "rust-mode"),
        ("/a.md", "text-mode"),
        ("/init.scm", "scheme-mode"),
        ("/Makefile", "fundamental-mode"),
    ] {
        visit(&mut s, path, "");
        assert_eq!(modes(&s), [mode], "{path}");
    }
    // A pattern declared later applies to the buffers already open.
    s.eval("(file-mode! \"Makefile\" \"text-mode\")").unwrap();
    assert_eq!(modes(&s), ["text-mode"]);
    // A mode asked for is kept.
    s.run("M-x r u s t - m o d e RET");
    s.eval("(file-mode! \"Makefile\" \"scheme-mode\")").unwrap();
    assert_eq!(modes(&s), ["rust-mode"]);
}

#[test]
fn a_minor_mode_s_keys_come_before_the_major_one_s_and_those_before_global_ones() {
    let mut s = with_keys(&["text-mode", "one-mode", "two-mode"]);
    s.eval(
        "(define-minor-mode \"one-mode\" \"One\" \"The first.\")
         (define-minor-mode \"two-mode\" \"Two\" \"The second.\")",
    )
    .unwrap();
    visit(&mut s, "/a.rs", "");
    assert_eq!(said(&mut s, "C-t"), ["global"]);
    visit(&mut s, "/a.txt", "");
    assert_eq!(said(&mut s, "C-t"), ["text-mode"]);
    s.run("M-x o n e - m o d e RET");
    assert_eq!(said(&mut s, "C-t"), ["one-mode"]);
    // The mode turned on later is looked in first.
    s.run("M-x t w o - m o d e RET");
    assert_eq!(said(&mut s, "C-t"), ["two-mode"]);
    assert_eq!(modes(&s), ["two-mode", "one-mode", "text-mode"]);
    s.run("M-x t w o - m o d e RET");
    assert_eq!(said(&mut s, "C-t"), ["one-mode"]);
    // Another buffer is not affected.
    visit(&mut s, "/b.txt", "");
    assert_eq!(said(&mut s, "C-t"), ["text-mode"]);
}

#[test]
fn a_prompt_has_no_mode_s_keys() {
    let mut s = with_keys(&["text-mode"]);
    visit(&mut s, "/a.txt", "");
    s.run("M-x");
    assert_eq!(said(&mut s, "C-t"), ["global"]);
}

#[test]
fn hooks_run_before_what_is_typed_next() {
    let mut s = Server::new();
    s.eval(
        "(add-hook! \"text-mode-hook\" \"mark\" (lambda (cx) (replace! cx 0 0 \"mode \")))
         (add-hook! \"file-opened-hook\" \"say\" (lambda (cx) (message! cx (buffer-name cx))))",
    )
    .unwrap();
    visit(&mut s, "/a.txt", "x");
    // Typed while the hooks run, so it waits for them.
    assert!(s.waiting(A));
    s.enter(A, "!");
    s.settle();
    assert_eq!(s.text(), "mode !x");
    assert_eq!(s.heard(), ["a.txt"]);
    // They have run, and do not again for showing the buffer again.
    visit(&mut s, "/b.rs", "");
    s.settle();
    visit(&mut s, "/a.txt", "x");
    s.settle();
    assert_eq!(s.text(), "mode !x");
}

#[test]
fn a_hook_is_replaced_and_removed_by_name() {
    let mut s = Server::new();
    s.eval(
        "(add-hook! \"text-mode-hook\" \"one\" (lambda (cx) (message! cx \"old\")))
         (add-hook! \"text-mode-hook\" \"two\" (lambda (cx) (message! cx \"two\")))
         (add-hook! \"text-mode-hook\" \"one\" (lambda (cx) (message! cx \"new\")))",
    )
    .unwrap();
    visit(&mut s, "/a.txt", "");
    s.settle();
    assert_eq!(s.heard(), ["two", "new"]);
    s.eval("(remove-hook! \"text-mode-hook\" \"two\")").unwrap();
    // Asking for the mode again runs its hook again.
    s.run("M-x t e x t - m o d e RET");
    assert_eq!(s.heard(), ["new"]);
}

#[test]
fn a_hook_that_fails_is_told_of_and_typing_goes_on() {
    let mut s = Server::new();
    s.eval("(add-hook! \"text-mode-hook\" \"bad\" (lambda (cx) (car 1)))")
        .unwrap();
    visit(&mut s, "/a.txt", "");
    s.settle();
    let heard = s.heard();
    assert!(heard[0].starts_with("run-hooks: "), "{heard:?}");
    s.enter(A, "x");
    assert_eq!(s.text(), "x");
}

#[test]
fn a_mode_there_is_none_of_is_told_of() {
    let mut s = Server::new();
    s.define("wrong", "(set-major-mode! cx \"no-mode\")");
    s.run("M-x w r o n g RET");
    assert_eq!(s.heard(), ["no major mode named no-mode"]);
    s.define("minor", "(set-minor-mode! cx \"text-mode\" #t)");
    s.run("M-x m i n o r RET");
    assert_eq!(s.heard(), ["no minor mode named text-mode"]);
    assert_eq!(modes(&s), ["scheme-mode"]);
    assert!(
        s.eval("(define-minor-mode \"isearch\" \"I\" \"Taken.\")")
            .is_err()
    );
    s.send(Event::SessionEnded { session: A });
}

/// Answers every write asked for, as one that succeeded, and says how many.
fn written(s: &mut Server) -> usize {
    let mut count = 0;
    loop {
        let asked = std::mem::take(&mut s.asked);
        let writes: Vec<_> = asked
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::WriteFile { request, .. } => Some(request),
                _ => None,
            })
            .collect();
        if writes.is_empty() {
            return count;
        }
        for request in writes {
            count += 1;
            assert!(count < 10, "saving does not stop");
            let result = Ok(FileStamp::of(b"written"));
            s.send(Event::FileWritten { request, result });
            s.settle();
        }
    }
}

#[test]
fn saving_runs_a_hook_whose_own_save_runs_none() {
    let mut s = Server::new();
    s.eval(
        "(add-hook! \"file-saved-hook\" \"mark\"
           (lambda (cx) (replace! cx 0 0 \"saved \") (save! cx)))",
    )
    .unwrap();
    visit(&mut s, "/a.txt", "x");
    s.settle();
    s.enter(A, "!");
    s.run("C-x C-s");
    // The user's write, then the hook's.
    assert_eq!(written(&mut s), 2);
    assert_eq!(s.text(), "saved !x");
    s.enter(A, "?");
    s.run("C-x C-s");
    assert_eq!(written(&mut s), 2);
}

#[test]
fn a_hook_before_saving_has_its_edits_saved() {
    let mut s = Server::new();
    s.eval(
        "(add-hook! \"before-save-hook\" \"mark\"
           (lambda (cx) (replace! cx 0 0 \"tidy \")))",
    )
    .unwrap();
    visit(&mut s, "/a.txt", "x");
    s.settle();
    // Nothing to save, nothing run.
    s.run("C-x C-s");
    assert_eq!(written(&mut s), 0);
    assert_eq!(s.text(), "x");
    s.enter(A, "!");
    s.run("C-x C-s");
    assert_eq!(s.text(), "tidy !x");
    assert!(
        s.asked.iter().any(|effect| matches!(
            effect,
            Effect::WriteFile { snapshot, .. } if snapshot.text.to_string() == "tidy !x"
        )),
        "{:?}",
        s.asked
    );
    assert_eq!(written(&mut s), 1);
}

#[test]
fn a_hook_before_saving_that_fails_or_saves_stops_nothing() {
    let mut s = Server::new();
    visit(&mut s, "/a.txt", "x");
    s.settle();
    // One that fails changes nothing, and the file is saved all the same.
    s.eval(
        "(add-hook! \"before-save-hook\" \"broken\"
           (lambda (cx) (replace! cx 0 0 \"half \") (car (list))))",
    )
    .unwrap();
    s.enter(A, "!");
    s.heard();
    s.run("C-x C-s");
    assert_eq!(s.text(), "!x");
    assert_eq!(written(&mut s), 1);
    let said = s.heard();
    assert!(
        said.iter().any(|said| said.contains("car")),
        "the failure is said: {said:?}"
    );
    // One that asks for a save, either way, does not run itself again.
    s.eval(
        "(add-hook! \"before-save-hook\" \"broken\"
           (lambda (cx) (replace! cx 0 0 \"a \") (run-command! cx \"save-buffer\")))",
    )
    .unwrap();
    s.enter(A, "?");
    s.run("C-x C-s");
    assert!(written(&mut s) <= 2);
    assert!(s.text().starts_with("a "), "{}", s.text());
    assert_eq!(s.text().matches("a ").count(), 1);
}

#[test]
fn quitting_a_hook_before_saving_saves_nothing() {
    let mut s = Server::new();
    s.eval("(add-hook! \"before-save-hook\" \"slow\" (lambda (cx) (let loop () (loop))))")
        .unwrap();
    visit(&mut s, "/a.txt", "x");
    s.settle();
    s.enter(A, "!");
    s.press(A, "C-x C-s");
    assert!(s.waiting(A));
    s.press(A, "C-g");
    assert!(!s.waiting(A));
    assert_eq!(written(&mut s), 0);
}

#[test]
fn a_buffer_saved_and_killed_at_once_runs_no_hook_before_it() {
    let mut s = Server::new();
    s.eval(
        "(add-hook! \"before-save-hook\" \"mark\"
           (lambda (cx) (replace! cx 0 0 \"tidy \")))
         (define-command \"save-and-close\" \"files\" \"Save the buffer and close it.\" \"a\"
           (lambda (cx) (save! cx) (kill-buffer! cx (buffer-id cx \"a.txt\"))))",
    )
    .unwrap();
    visit(&mut s, "/a.txt", "x");
    s.settle();
    s.enter(A, "!");
    s.send(Event::Invoke {
        session: A,
        command: "save-and-close".to_owned(),
    });
    s.settle();
    assert!(
        s.asked.iter().any(|effect| matches!(
            effect,
            Effect::WriteFile { snapshot, .. } if snapshot.text.to_string() == "!x"
        )),
        "{:?}",
        s.asked
    );
    assert_eq!(written(&mut s), 1);
}

/// The example of the guide, as it is written there.
#[test]
fn the_guide_s_hook_before_saving_ends_a_file_with_a_line_break() {
    let guide = include_str!("../../../docs/site/modes.md");
    let (_, after) = guide.split_once("### Before saving").unwrap();
    let (_, block) = after.split_once("```scheme\n").unwrap();
    let (example, _) = block.split_once("```").unwrap();
    let mut s = Server::new();
    s.eval(example).unwrap();
    visit(&mut s, "/a.txt", "x");
    s.settle();
    s.enter(A, "!");
    s.run("C-x C-s");
    assert_eq!(s.text(), "!x\n");
    assert_eq!(written(&mut s), 1);
    // One that ends in a line break is left as it is.
    s.enter(A, "?");
    s.run("C-x C-s");
    assert_eq!(s.text(), "!?x\n");
    assert_eq!(written(&mut s), 1);
}
