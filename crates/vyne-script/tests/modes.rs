//! Modes, their keys and their hooks, as Scheme declares them.

use crate::common;

use common::*;
use vyne_core::*;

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
        ("/a.md", "markdown-mode"),
        ("/a.txt", "text-mode"),
        ("/init.scm", "scheme-mode"),
        ("/a.unknown", "fundamental-mode"),
        ("/Makefile", "make-mode"),
    ] {
        visit(&mut s, path, "");
        s.settle();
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

/// A server whose hooks each add a word to the list `*ran*`.
fn with_hooks_of_input(hooks: &[&str]) -> Server {
    let mut s = Server::new();
    s.eval("(define *ran* (list))").unwrap();
    for hook in hooks {
        s.eval(&format!(
            "(add-hook! \"{hook}\" \"note\"
               (lambda (cx) (set! *ran* (append *ran* (list \"{hook}\")))))"
        ))
        .unwrap();
    }
    s.define("ran", "(message! cx (string-join *ran* \" \"))");
    s
}

fn ran(s: &mut Server) -> String {
    s.heard();
    s.run("M-x r a n RET");
    s.heard().pop().unwrap_or_default()
}

#[test]
fn prompts_searches_and_arguments_run_hooks_coming_and_going() {
    let hooks = [
        "isearch-hook",
        "isearch-exit-hook",
        "universal-argument-hook",
        "universal-argument-exit-hook",
    ];
    let mut s = with_hooks_of_input(&hooks);
    s.open(A, "/a.txt", "one two one");
    s.run("M-<");
    // In the search while it goes on, and out once it has ended.
    s.run("C-s t w o");
    s.run("RET");
    assert_eq!(ran(&mut s), "isearch-hook isearch-exit-hook");
    s.eval("(set! *ran* (list))").unwrap();
    // The digits go into the argument, which the command after them takes.
    s.run("C-u 1 2 x");
    assert!(s.text().contains(&"x".repeat(12)), "{}", s.text());
    assert_eq!(
        ran(&mut s),
        "universal-argument-hook universal-argument-exit-hook"
    );
    // C-g leaves as an answer does, once the hook of coming in has run: before that
    // it would give up on the hook instead.
    s.eval("(set! *ran* (list))").unwrap();
    s.run("C-s");
    s.run("C-g");
    assert_eq!(ran(&mut s), "isearch-hook isearch-exit-hook");
}

#[test]
fn a_hook_of_a_prompt_runs_in_it_before_what_is_typed() {
    let mut s = Server::new();
    s.eval(
        "(define *left* 0)
         (add-hook! \"minibuffer-hook\" \"seed\"
           (lambda (cx)
             (when (equal? (prompt-command cx) \"ask\")
               (replace! cx 0 (buffer-size cx) \"ab\"))))
         (add-hook! \"minibuffer-exit-hook\" \"count\"
           (lambda (cx) (set! *left* (+ *left* 1))))",
    )
    .unwrap();
    s.define(
        "ask",
        "(if (prompt-answer cx)
             (message! cx (string-append \"answered \" (prompt-answer cx)))
             (prompt-text! cx \"Say: \" \"ask\" \"\"))",
    );
    s.run("M-x a s k RET");
    // Typed after what the hook put there.
    s.run("c RET");
    assert!(s.heard().contains(&"answered abc".to_owned()));
    // The prompt of M-x, then the command's own.
    s.define("left", "(message! cx (number->string *left*))");
    s.run("M-x l e f t RET");
    let heard = s.heard();
    assert!(!heard.is_empty() && heard[0] != "0", "{heard:?}");
}

#[test]
fn only_vyne_s_input_modes_are_input_modes() {
    let mut s = Server::new();
    let error = s
        .eval("(%define-input-mode \"mine\" \"Mine\" \"No.\")")
        .unwrap_err();
    assert!(error.contains("the input modes are"), "{error}");
    s.run("C-u C-h m i s e a r c h RET");
    let page = s.text();
    assert!(page.starts_with("isearch is an input mode"), "{page}");
    assert!(page.contains("isearch-toggle-regexp"), "{page}");
}

#[test]
fn every_hook_of_vyne_s_is_documented() {
    let s = Server::new();
    let added = s.scripts.documentation();
    let added = added.iter().find(|function| function.name == "add-hook!");
    let about = &added.expect("documented").description;
    let page = include_str!("../../../docs/site/modes.md");
    for hook in HOOKS {
        assert!(about.contains(hook), "add-hook! does not mention {hook}");
        assert!(page.contains(hook), "modes.md does not mention {hook}");
    }
}

/// Adds a hook that says its name and what it is about.
fn telling(s: &mut Server, hook: &str) {
    s.eval(&format!(
        "(add-hook! \"{hook}\" \"tell\"
           (lambda (cx)
             (message! cx (string-join (cons \"{hook}\" (hook-data cx)) \"|\"))))"
    ))
    .unwrap();
}

#[test]
fn switching_and_killing_buffers_run_hooks_by_themselves() {
    let mut s = Server::new();
    s.open(A, "/a.txt", "a");
    s.open(A, "/b.txt", "b");
    s.settle();
    telling(&mut s, "buffer-switched-hook");
    telling(&mut s, "buffer-killed-hook");
    s.heard();
    s.run("C-x b a . t x t RET");
    assert_eq!(s.heard(), ["buffer-switched-hook|b.txt"]);
    // A key that stays in the buffer runs nothing.
    s.run("C-f");
    assert_eq!(s.heard(), [""; 0]);
    s.run("C-x k RET");
    let heard = s.heard();
    assert!(
        heard.contains(&"buffer-killed-hook|a.txt|/a.txt".to_owned()),
        "{heard:?}"
    );
    // So does moving the keyboard to a window on another buffer.
    s.run("C-x 3 C-x b * s c r a t c h * RET");
    s.heard();
    s.run("C-x o");
    assert_eq!(s.heard(), ["buffer-switched-hook|*scratch*"]);
    s.run("C-x o C-x 1");
    s.run("C-x b a . t x t RET");
    s.heard();
    // The buffer come from is gone.
    assert!(
        heard.contains(&"buffer-switched-hook|".to_owned()),
        "{heard:?}"
    );
}

#[test]
fn a_client_attaching_runs_a_hook_for_it() {
    let mut s = Server::new();
    telling(&mut s, "session-started-hook");
    let session = SessionId(3);
    s.send(Event::SessionStarted { session, user: 3 });
    while s.waiting(session) {
        let report = s.reports.recv_timeout(LIMIT).unwrap();
        s.send(report);
    }
    assert_eq!(s.said, [(session, "session-started-hook".to_owned())]);
}

#[test]
fn turning_a_mode_off_runs_its_hook() {
    let mut s = Server::new();
    s.eval("(define-minor-mode \"quiet-mode\" \"Quiet\" \"Say less.\")")
        .unwrap();
    for hook in [
        "quiet-mode-hook",
        "quiet-mode-exit-hook",
        "scheme-mode-exit-hook",
    ] {
        telling(&mut s, hook);
    }
    s.heard();
    s.run("M-x q u i e t - m o d e RET");
    assert_eq!(s.heard(), ["quiet-mode-hook"]);
    s.run("M-x q u i e t - m o d e RET");
    assert_eq!(s.heard(), ["quiet-mode-exit-hook"]);
    // A major mode is left for the one that takes its place.
    s.run("M-x t e x t - m o d e RET");
    assert_eq!(s.heard(), ["scheme-mode-exit-hook"]);
}

#[test]
fn hooks_that_set_one_another_off_are_stopped() {
    let mut s = Server::new();
    s.open(A, "/a.txt", "a");
    s.settle();
    // Every switch makes another.
    s.eval(
        "(define *runs* 0)
         (add-hook! \"buffer-switched-hook\" \"again\"
           (lambda (cx)
             (set! *runs* (+ *runs* 1))
             (run-command! cx \"next-buffer\")))",
    )
    .unwrap();
    s.heard();
    s.run("C-x b * s c r a t c h * RET");
    let heard = s.heard();
    let stopped = heard
        .iter()
        .filter(|text| text.starts_with("stopped running hooks"))
        .count();
    assert_eq!(stopped, 1, "{heard:?}");
    // Typing goes on, and the next thing done starts afresh.
    s.eval("(remove-hook! \"buffer-switched-hook\" \"again\")")
        .unwrap();
    s.define("runs", "(message! cx (number->string *runs*))");
    s.run("M-x r u n s RET");
    assert_eq!(s.heard(), ["16"]);
}

#[test]
fn language_health_lists_each_language_with_its_grammar_and_servers() {
    let mut s = Server::new();
    s.eval(
        "(define-language-server! \"fake-sh\" (list \"vyne-no-such-program\")
           (list (list \"sh-mode\" \"shellscript\")) (list))",
    )
    .unwrap();
    s.run("M-x l a n g u a g e - h e a l t h RET");
    // The programs are looked for beside the editor.
    assert!(s.text().starts_with("Looking"), "{}", s.text());
    until(&mut s, |s| !s.text().starts_with("Looking"));
    let text = s.text();
    let has = |name: &str, wanted: &str| {
        let line = text.lines().find(|line| line.starts_with(name));
        let line = line.unwrap_or_else(|| panic!("no {name} in:\n{text}"));
        assert!(line.contains(wanted), "{wanted} in {line}");
    };
    has("rust ", "built in");
    has("rust ", "rust-analyzer");
    has("rust ", "debug: ");
    has("python ", "ty");
    // The tests do not fetch grammars.
    has("zig ", "not built");
    // What is declared here is the user's, and comes first.
    let shell = text.find("\nsh ").expect("the shell is listed");
    assert!(shell < text.find("\nrust ").unwrap(), "{text}");
    assert!(text.contains("✗ fake-sh*"), "{text}");
}
