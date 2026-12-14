//! What Scheme can do with an open prompt, as `docs/features/prompts.md` describes.

use crate::common;

use std::sync::mpsc;

use common::*;
use vyne_core::*;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;

/// A server where `C-t` asks to choose among `undo`, `redo` and `save`, `C-o` asks
/// for a file in `/d/`, `C-r` asks for text, and each answer is said.
fn asking(s: &mut Server) {
    s.define(
        "got",
        r#"(message! cx (string-append "got " (prompt-answer cx)))"#,
    );
    s.command(
        "ask",
        "C-t",
        r#"(prompt! cx "Which: " "got" (list "undo" "redo" "save"))"#,
    );
    s.command(
        "ask-file",
        "C-o",
        r#"(prompt-file! cx "File: " "got" "/d/")"#,
    );
    s.command("ask-text", "C-r", r#"(prompt-text! cx "Text: " "got" "t")"#);
    s.command(
        "tell",
        "C-j",
        r#"(message! cx (to-string (list (prompt-candidates cx) (prompt-selected cx))))"#,
    );
}

fn server() -> Server {
    let mut s = Server::new();
    asking(&mut s);
    s
}

/// Answers every listing asked for since the last call.
fn list(s: &mut Server) {
    for effect in std::mem::take(&mut s.asked) {
        let Effect::ListDirectory { request, path } = effect else {
            continue;
        };
        let names: &[(&str, bool)] = match path.to_str() {
            Some("/d/") => &[("sub", true), ("same", false), (".hidden", false)],
            Some("/d/sub/") => &[("deeper", true), ("same", false), ("sum", false)],
            _ => &[],
        };
        let entries = names.iter().map(|&(name, directory)| DirEntry {
            name: name.to_owned(),
            directory,
            ..DirEntry::default()
        });
        let result = Ok(entries.collect());
        s.send(Event::DirectoryListed { request, result });
    }
}

/// A's prompt as its label, input, cursor, matches and selection.
fn prompt(s: &Server, session: SessionId) -> Option<String> {
    let prompt = s.editor.session(session).unwrap().prompt()?;
    let matching: Vec<&str> = prompt
        .candidates_from(0)
        .map(|candidate| candidate.text.as_str())
        .collect();
    Some(format!(
        "{}{:?} at {} of {matching:?} at {:?}",
        prompt.label(),
        prompt.input(),
        prompt.cursor(),
        prompt.selected()
    ))
}

fn input(s: &Server, session: SessionId) -> String {
    let prompt = s.editor.session(session).unwrap().prompt();
    prompt.expect("a prompt is open").input()
}

fn selected(s: &Server, session: SessionId) -> Option<usize> {
    let prompt = s.editor.session(session).unwrap().prompt();
    prompt.expect("a prompt is open").selected()
}

#[test]
fn a_command_in_a_prompt_reads_its_candidates_and_the_selection() {
    let mut s = server();
    s.run("C-j");
    assert_eq!(s.heard(), ["(#false #false)"]);
    s.run("C-t d o C-n C-j");
    assert_eq!(s.heard(), [r#"(("undo" "redo") 1)"#]);
    // Each on its own: C-g would give up on a command still running.
    for keys in ["z C-j", "C-g", "C-r", "C-j", "C-g"] {
        s.run(keys);
    }
    assert_eq!(s.heard(), ["(() #false)", "Quit", "(() #false)", "Quit"]);
    s.run("C-o");
    s.run("C-j");
    assert_eq!(s.heard(), ["(() #false)"]);
    list(&mut s);
    s.run("C-j");
    assert_eq!(s.heard(), [r#"(("/d/same" "/d/sub/") #false)"#]);
    // The buffer has the other session's own view of things.
    s.press(B, "C-j");
    s.settle();
    assert_eq!(s.heard(), ["(#false #false)"]);
}

#[test]
fn a_command_in_a_prompt_chooses_and_answers() {
    let mut s = server();
    s.command("second", "C-c s", "(select-candidate! cx 1)");
    s.command(
        "take-second",
        "C-c 9",
        r#"(select-candidate! cx 1) (accept-candidate! cx) (message! cx "taking")"#,
    );
    s.command(
        "take-input",
        "C-c i",
        r#"(replace! cx (buffer-size cx) (buffer-size cx) "do") (accept-input! cx)
           (run-command! cx "got-more")"#,
    );
    s.define("got-more", r#"(message! cx "and more")"#);
    s.run("C-t C-c s");
    assert_eq!(selected(&s, A), Some(1));
    assert!(s.heard().is_empty());
    s.run("C-p C-c 9");
    assert_eq!(s.heard(), ["taking", "got redo"]);
    assert_eq!(prompt(&s, A), None);

    s.run("C-r C-c i");
    assert_eq!(s.heard(), ["got tdo", "and more"]);
    assert_eq!(prompt(&s, A), None);
    assert_eq!(s.text(), "");

    s.run("C-o");
    list(&mut s);
    s.run("C-c 9");
    assert_eq!(s.heard(), ["taking"]);
    assert_eq!(input(&s, A), "/d/sub/");
    list(&mut s);
    s.run("C-c 9");
    assert_eq!(s.heard(), ["taking", "got /d/sub/same"]);
}

#[test]
fn what_cannot_be_done_is_an_error_and_the_command_does_nothing() {
    let mut s = server();
    let bodies = [
        ("(select-candidate! cx 0)", "there is no prompt"),
        ("(accept-candidate! cx)", "there is no prompt"),
        ("(accept-input! cx)", "there is no prompt"),
        ("(select-candidate! cx -1)", "-1 is negative"),
    ];
    s.enter(A, "text");
    for (number, (body, error)) in bodies.into_iter().enumerate() {
        let name = format!("wrong-{number}");
        let body = format!(r#"(replace! cx 0 0 "no ") {body}"#);
        s.define(&name, &body);
        s.send(Event::Invoke {
            session: A,
            command: name.clone(),
        });
        s.settle();
        let heard = s.heard();
        assert_eq!(heard.len(), 1, "{body}: {heard:?}");
        assert!(heard[0].starts_with(&name), "{heard:?}");
        assert!(heard[0].contains(error), "{body}: {heard:?}");
        assert_eq!(s.text(), "text");
    }

    s.command(
        "third",
        "C-c 3",
        r#"(replace! cx 0 0 "no ") (accept-input! cx) (select-candidate! cx 3)"#,
    );
    s.command(
        "negative",
        "C-c y",
        "(accept-input! cx) (select-candidate! cx -1)",
    );
    s.command("first", "C-c 0", "(select-candidate! cx 0)");
    s.run("C-t");
    let open = prompt(&s, A);
    for (keys, error) in [
        ("C-c 3", "there is no candidate 3 among 3"),
        ("C-c y", "-1 is negative"),
    ] {
        s.run(keys);
        let heard = s.heard();
        assert_eq!(heard.len(), 1, "{heard:?}");
        assert!(heard[0].contains(error), "{heard:?}");
        assert_eq!(prompt(&s, A), open);
    }
    s.run("z z C-c 0");
    let heard = s.heard();
    assert!(
        heard[0].contains("there is no candidate 0 among 0"),
        "{heard:?}"
    );
    // No refusal of the core's left it unable to go on.
    s.run("DEL DEL RET");
    assert_eq!(s.heard(), ["got undo"]);
}

/// The new functions' examples in help are written to do nothing outside a prompt,
/// so they are run in one too.
#[test]
fn the_examples_run_in_a_prompt() {
    let mut s = server();
    let names = [
        "prompt-candidates",
        "prompt-selected",
        "select-candidate!",
        "accept-candidate!",
        "accept-input!",
    ];
    let documented = s.scripts.documentation();
    for (number, name) in names.into_iter().enumerate() {
        let function = documented.iter().find(|function| function.name == name);
        let function = function.expect("it is documented");
        assert_eq!(function.category, "prompts");
        let command = format!("example-{number}");
        s.define(&command, &function.example);
        // Text answers either way of accepting.
        s.run(if name == "accept-input!" {
            "C-r"
        } else {
            "C-t"
        });
        s.send(Event::Invoke {
            session: A,
            command,
        });
        s.settle();
        let heard = s.heard();
        let expected: &[&str] = match name {
            "prompt-candidates" => &["3"],
            "prompt-selected" => &["undo"],
            "accept-candidate!" => &["got undo"],
            "accept-input!" => &["got t"],
            _ => &[],
        };
        assert_eq!(heard, expected, "{name}");
        let answered = name.starts_with("accept");
        assert_eq!(prompt(&s, A).is_none(), answered, "{name}");
        if !answered {
            s.run("C-g");
            s.heard();
        }
    }
}

#[test]
fn the_user_pages_example_does_what_it_says() {
    let page = include_str!("../../../docs/site/prompts.md");
    let examples: Vec<&str> = page
        .split("```scheme\n")
        .skip(1)
        .map(|rest| rest.split_once("```").expect("the block ends").0)
        .collect();
    // The others are tried in guides.rs.
    let example = examples
        .iter()
        .find(|code| code.contains("'minibuffer-insert-candidate"))
        .expect("the page has it");
    let mut s = server();
    s.eval(example).unwrap();

    // Several left: the selected one goes into the input.
    s.run("C-t C-n TAB");
    assert_eq!(input(&s, A), "redo");
    assert_eq!(s.editor.session(A).unwrap().prompt().unwrap().cursor(), 4);
    assert!(s.heard().is_empty());
    // One change, to undo in one step.
    s.run("C-/");
    assert_eq!(input(&s, A), "");
    // One left: it is the answer.
    s.run("s a TAB");
    assert_eq!(s.heard(), ["got save"]);
    assert_eq!(prompt(&s, A), None);
    // None left.
    s.run("C-t z TAB");
    assert_eq!(s.heard(), ["No match"]);
    assert_eq!(input(&s, A), "z");
    s.run("C-g");
    s.heard();
    // A directory that is the only one left is gone into.
    s.run("C-o");
    list(&mut s);
    s.run("s u TAB");
    assert_eq!(input(&s, A), "/d/sub/");
    list(&mut s);
    // Bytes, not characters, are counted for the cursor.
    s.run("C-g");
    s.heard();
    s.command(
        "accented",
        "C-q",
        r#"(prompt! cx "Which: " "got" (list "été" "étage"))"#,
    );
    s.run("C-q TAB");
    assert_eq!(input(&s, A), "été");
    assert_eq!(s.editor.session(A).unwrap().prompt().unwrap().cursor(), 5);
}

/// The six keys of a prompt, written in Scheme.
const IN_SCHEME: &str = r#"
(define (again name procedure)
  (define-command name "prompts" "A key of a prompt, in Scheme." "C-g" procedure))
(define (step cx by)
  (define at (prompt-selected cx))
  (define count (length (prompt-candidates cx)))
  ;; With none selected, down begins at the first and up at the last.
  (define from (or at (if (> by 0) -1 0)))
  (if (> count 0)
      (select-candidate! cx (modulo (+ from by) count))
      #f))
(again "minibuffer-accept" (lambda (cx) (accept-candidate! cx)))
(again "minibuffer-accept-input" (lambda (cx) (accept-input! cx)))
(again "minibuffer-next-candidate" (lambda (cx) (step cx 1)))
(again "minibuffer-previous-candidate" (lambda (cx) (step cx -1)))
(again "minibuffer-insert-candidate"
  (lambda (cx)
    (define at (or (prompt-selected cx)
                   (if (null? (prompt-candidates cx)) #f 0)))
    (if at
        (let* ([chosen (list-ref (prompt-candidates cx) at)]
               [end (text-size cx chosen)])
          (replace! cx 0 (buffer-size cx) chosen)
          (select! cx (list (list end end)) 0))
        (message! cx "No match"))))
(again "minibuffer-backward-delete"
  (lambda (cx)
    (define end (list-ref (car (selections cx)) 1))
    (define before (buffer-substring cx 0 end))
    ;; The name before a / that ends the text before the cursor.
    (define parts (split-many before "/"))
    (define name
      (if (and (prompt-for-file? cx) (ends-with? before "/"))
          (list-ref parts (- (length parts) 2))
          ""))
    (cond
      [(equal? end 0) (message! cx "Beginning of buffer")]
      [else
       (define last (substring before (- (string-length before) 1) (string-length before)))
       (define width
         (if (equal? name "") (text-size cx last) (+ 1 (text-size cx name))))
       (replace! cx (- end width) end "")])))
"#;

#[test]
fn the_keys_written_in_scheme_do_what_the_helpers_do() {
    let keys = [
        "C-n", "C-n", "C-n", "C-p", "C-p", "TAB", "TAB", "RET", "RET", "RET", "M-RET", "DEL",
        "DEL", "C-b", "C-a", "C-e", "C-/", "C-/", "C-M-_", "C-g", "C-t", "C-t", "C-o", "C-o",
        "C-r", "a", "d", "e", "o", "s", "u", "/", ".",
    ];
    let mut rust = server();
    let mut scheme = server();
    scheme.eval(IN_SCHEME).unwrap();
    for name in helper_names().filter(|name| name.starts_with("minibuffer-")) {
        let command = scheme.editor.registry().get(name).unwrap();
        assert!(matches!(command.run, Run::Script), "{name}");
    }
    let (mut answers, mut descents, mut refusals, mut moves) = (0, 0, 0, 0);
    for seed in 1..=80_u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        for s in [&mut rust, &mut scheme] {
            s.run("C-g C-g");
            s.heard();
        }
        for step in 0..150 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let key = keys[(state % keys.len() as u64) as usize];
            // The directory is not listed at once every time.
            let listing = state >> 32 & 3 != 0;
            let before = prompt(&rust, A);
            for s in [&mut rust, &mut scheme] {
                s.run(key);
                if listing {
                    list(s);
                }
            }
            let (expected, found) = (rust.heard(), scheme.heard());
            let context = format!("seed {seed} step {step}: {key} after {before:?}");
            assert_eq!(found, expected, "{context}");
            assert_eq!(prompt(&scheme, A), prompt(&rust, A), "{context}");
            answers += expected
                .iter()
                .filter(|said| said.starts_with("got "))
                .count();
            refusals += expected.iter().filter(|said| *said == "No match").count();
            let after = prompt(&rust, A);
            let entered = |prompt: &Option<String>, directory: &str| {
                prompt.as_ref().is_some_and(|p| p.contains(directory))
            };
            descents += usize::from(
                key == "RET"
                    && entered(&after, r#""/d/sub/" at"#)
                    && !entered(&before, r#""/d/sub/" at"#),
            );
            moves += usize::from(["C-n", "C-p"].contains(&key) && before != after);
        }
    }
    assert!(
        answers > 50 && descents > 5 && refusals > 20 && moves > 100,
        "{answers} {descents} {refusals} {moves}"
    );
}

#[test]
fn every_candidate_a_prompt_keeps_reaches_scheme() {
    let mut s = server();
    s.command(
        "ask-many",
        "C-c m",
        r#"(prompt! cx "Which: " "got"
             (map (lambda (n) (string-append "c" (number->string n))) (range 0 10001)))"#,
    );
    s.command(
        "take-last",
        "C-c l",
        r#"(define candidates (prompt-candidates cx))
           (message! cx (number->string (length candidates)))
           (select-candidate! cx (- (length candidates) 1))
           (accept-candidate! cx)"#,
    );
    s.command("take-beyond", "C-c 8", "(select-candidate! cx 10000)");
    s.run("C-c m C-c 8");
    let heard = s.heard();
    assert!(
        heard[0].contains("there is no candidate 10000 among 10000"),
        "{heard:?}"
    );
    s.run("C-c l");
    assert_eq!(s.heard(), ["10000", "got c9999"]);
}

/// A server whose scripts can say that they have started, and then never end.
fn reporting() -> (Server, mpsc::Receiver<()>) {
    let (started, receiver) = mpsc::channel();
    let mut s = Server::with(move |engine| {
        let started = std::sync::Mutex::new(started.clone());
        engine.register_fn("started!", move || {
            let _ = started.lock().unwrap().send(());
        });
    });
    asking(&mut s);
    s.eval("(define (spin) (spin))").unwrap();
    s.command("hang", "C-c h", "(started!) (spin)");
    (s, receiver)
}

#[test]
fn keys_of_a_prompt_answer_while_a_script_never_ends() {
    let (mut s, started) = reporting();
    s.eval(
        r#"(define-command "next-in-scheme" "prompts" "Select the next." "C-g"
             (lambda (cx) (select-candidate! cx (+ (prompt-selected cx) 1))))
           (bind-key-in "minibuffer" "C-j" "next-in-scheme")"#,
    )
    .unwrap();
    s.run("C-t");
    s.press(B, "C-c h");
    started.recv_timeout(LIMIT).expect("the script starts");

    // Nothing here waits: each key has had its effect when it has been handled.
    s.press(A, "d o");
    assert_eq!(input(&s, A), "do");
    s.press(A, "C-n");
    assert_eq!(selected(&s, A), Some(1));
    s.press(A, "<up>");
    assert_eq!(selected(&s, A), Some(0));
    s.press(A, "<down> TAB");
    assert_eq!(input(&s, A), "redo");
    assert!(!s.waiting(A));

    // A command in Scheme waits its turn, and its session with it.
    s.press(A, "DEL DEL C-j x");
    assert!(s.waiting(A));
    assert_eq!(input(&s, A), "re");
    assert_eq!(selected(&s, A), Some(0));
    assert_eq!(s.editor.session(A).unwrap().waiting(), 1);
    s.press(A, "C-g");
    assert_eq!(s.heard(), ["Quit"]);
    assert!(!s.waiting(A) && s.waiting(B));
    // The prompt is as it was, and what waited is dropped.
    assert_eq!(input(&s, A), "re");
    s.press(A, "C-a C-d");
    assert_eq!(input(&s, A), "e");
    // The answer's command is a script, so it waits too.
    s.press(A, "DEL C-d RET");
    assert_eq!(prompt(&s, A), None);
    assert!(s.waiting(A));
    s.press(A, "C-g");
    assert!(s.waiting(B));

    s.press(B, "C-g");
    s.heard();
    // The scripts given up on say nothing when their turn has gone by.
    s.run("C-t C-j RET");
    assert_eq!(s.heard(), ["got redo"]);
}

#[test]
fn quitting_a_command_that_has_asked_to_accept_accepts_nothing() {
    let (mut s, started) = reporting();
    s.command(
        "accept-and-hang",
        "C-c 9",
        r#"(replace! cx 0 0 "sa") (select-candidate! cx 1) (accept-candidate! cx)
           (accept-input! cx) (started!) (spin)"#,
    );
    s.run("C-t");
    let open = prompt(&s, A);
    s.press(A, "C-c 9");
    started.recv_timeout(LIMIT).expect("the script starts");
    s.press(A, "C-g");
    assert_eq!(s.heard(), ["Quit"]);
    assert_eq!(prompt(&s, A), open);
    // The script has been stopped, so the next one runs.
    s.run("C-j");
    assert_eq!(s.heard(), [r#"(("undo" "redo" "save") 0)"#]);
    assert_eq!(prompt(&s, A), open);
}

#[test]
fn a_prompt_matches_in_the_style_set_chosen_or_cycled_to() {
    let mut s = server();
    // The setting, from the first key on.
    s.eval(r#"(set-setting! "matching-style" "flex")"#).unwrap();
    s.run("C-t u d");
    let flex = |s: &Server| prompt(s, A).unwrap();
    assert!(flex(&s).contains(r#"of ["undo"]"#), "{}", flex(&s));
    // The next styles after flex, from the input as it is.
    s.run("C-c C-s");
    assert_eq!(s.heard(), ["Matching: words"]);
    assert!(flex(&s).contains("of []"), "{}", flex(&s));
    s.run("C-c C-s C-c C-s C-c C-s C-c C-s");
    assert_eq!(s.heard().last().unwrap(), "Matching: flex");
    assert!(flex(&s).contains(r#"of ["undo"]"#), "{}", flex(&s));
    s.run("C-g");
    s.heard();
    // A style the asking command chooses comes before the setting.
    s.command(
        "ask-prefix",
        "C-c p",
        r#"(prompt! cx "Which: " "got" (list "undo" "redo"))
           (set-matching-style! cx "prefix")"#,
    );
    s.run("C-c p d o");
    assert!(flex(&s).contains("of []"), "{}", flex(&s));
    s.run("C-g");
    // A setting that names no style is refused and changes nothing.
    let error = s.eval(r#"(set-setting! "matching-style" "nearly")"#);
    assert!(error.unwrap_err().contains("takes one of words, prefix"));
    s.run("C-t u d");
    assert!(flex(&s).contains(r#"of ["undo"]"#), "{}", flex(&s));
}

#[test]
fn a_style_is_refused_where_there_is_no_prompt_or_no_such_style() {
    let mut s = server();
    s.command("outside", "C-c o", r#"(set-matching-style! cx "flex")"#);
    s.command("wrong", "C-c w", r#"(set-matching-style! cx "nearly")"#);
    s.run("C-c o");
    assert_eq!(s.heard(), ["outside: there is no prompt"]);
    s.run("C-t C-c w");
    let said = s.heard().join("\n");
    assert!(said.contains("not nearly"), "{said}");
}

#[test]
fn exporting_lists_the_matches_in_a_buffer_and_closes_the_prompt() {
    let mut s = server();
    s.run("C-t d o C-c C-e");
    assert_eq!(prompt(&s, A), None);
    assert_eq!(s.text(), "undo\nredo\n");
    let window = s.editor.session(A).unwrap().window();
    assert_eq!(
        s.editor.buffer(window.buffer).unwrap().name(),
        "*candidates*"
    );
    // The answer was never given.
    assert!(s.heard().is_empty());
    // A file's matches keep their directory.
    s.run("C-o");
    list(&mut s);
    s.run("C-c C-e");
    assert_eq!(s.text(), "/d/same\n/d/sub/\n");
}

#[test]
fn a_source_finds_the_candidates_of_each_input() {
    let mut s = Server::new();
    s.define(
        "got",
        r#"(message! cx (string-append "got " (prompt-answer cx)))"#,
    );
    s.command(
        "ask",
        "C-t",
        r#"(prompt! cx "Twice: " "got"
             (lambda (input)
               (list (string-append input input) (list "other" "calm"))))"#,
    );
    s.run("C-t");
    assert_eq!(found(&mut s), [" ", "other calm"]);
    s.enter(A, "ab");
    assert_eq!(found(&mut s), ["abab ", "other calm"]);
    // It is not one of the tasks there are to cancel.
    s.heard();
    s.command(
        "tell",
        "C-j",
        r#"(message! cx (to-string (running-tasks)))"#,
    );
    s.run("C-j");
    assert_eq!(s.heard(), ["()"]);
    s.run("RET");
    assert_eq!(s.heard(), ["got abab"]);
}

#[test]
fn a_source_that_fails_is_said_so() {
    let mut s = Server::new();
    s.define("got", "void");
    s.command(
        "ask",
        "C-t",
        r#"(prompt! cx "N: " "got" (lambda (input) 3))"#,
    );
    s.run("C-t");
    assert_eq!(found(&mut s), Vec::<String>::new());
    let heard = s.heard().join(" ");
    assert!(heard.contains("cannot find candidates: "), "{heard}");
}

#[test]
fn a_source_that_never_ends_is_stopped_with_its_prompt() {
    let mut s = Server::new();
    s.eval("(define (spin) (spin))").unwrap();
    s.define("got", "void");
    s.command(
        "ask",
        "C-t",
        r#"(prompt! cx "Slow: " "got" (lambda (input) (spin)))"#,
    );
    s.command(
        "ask-fast",
        "C-o",
        r#"(prompt! cx "Fast: " "got" (lambda (input) (list "here")))"#,
    );
    // More times than there are workers.
    for _ in 0..5 {
        s.run("C-t");
        s.enter(A, "x");
        s.run("C-g");
    }
    s.run("C-o");
    assert_eq!(found(&mut s), ["here "]);
}

fn offered(s: &Server) -> Vec<String> {
    let prompt = s.editor.session(A).unwrap().prompt();
    let candidates = prompt.expect("a prompt is open").candidates_from(0);
    candidates.map(|candidate| candidate.text.clone()).collect()
}

#[test]
fn history_order_lists_earlier_choices_first_the_latest_first() {
    let mut s = server();
    // Choose "save" and then "redo".
    s.run("C-t s a v e RET");
    s.run("C-t r e d o RET");
    s.run("C-t");
    assert_eq!(offered(&s), ["undo", "redo", "save"]);
    // For the open prompt, and back.
    s.run("C-c C-o");
    assert_eq!(offered(&s), ["redo", "save", "undo"]);
    s.run("C-c C-o");
    assert_eq!(offered(&s), ["undo", "redo", "save"]);
    s.run("C-g");
    // Always, from the setting; what is typed in full stays first.
    s.eval(r#"(set-setting! "history-order" #t)"#).unwrap();
    s.run("C-t");
    assert_eq!(offered(&s), ["redo", "save", "undo"]);
    s.run("d o");
    assert_eq!(offered(&s), ["redo", "undo"]);
    s.run("C-g");
    // Another command's choices are its own.
    s.command(
        "ask-again",
        "C-o",
        r#"(prompt! cx "Other: " "tell" (list "undo" "redo" "save"))"#,
    );
    s.run("C-o");
    assert_eq!(offered(&s), ["undo", "redo", "save"]);
}

#[test]
fn history_order_goes_by_the_files_opened_in_the_directory() {
    let mut s = server();
    s.run("C-o");
    list(&mut s);
    s.run("s a m e RET");
    s.run("C-o");
    list(&mut s);
    assert_eq!(offered(&s), ["same", "sub/"]);
    s.run("C-c C-o");
    list(&mut s);
    assert_eq!(offered(&s), ["same", "sub/"]);
    // A directory counts when something below it was chosen.
    s.run("s u b RET");
    list(&mut s);
    s.run("s u m RET");
    s.run("C-o");
    list(&mut s);
    s.run("C-c C-o");
    assert_eq!(offered(&s), ["sub/", "same"]);
}

#[test]
fn what_was_evaluated_before_is_listed_but_runs_only_if_chosen() {
    let mut s = server();
    s.run("M-: 1 2 RET");
    s.run("M-: 1");
    assert_eq!(
        prompt(&s, A).unwrap(),
        r#"Eval: "1" at 1 of ["12"] at None"#
    );
    s.run("RET");
    assert_eq!(s.heard(), ["12", "1"]);
    s.run("M-:");
    assert_eq!(offered(&s), ["1", "12"]);
    s.run("C-n C-n RET");
    assert_eq!(s.heard(), ["12"]);
}

#[test]
fn what_an_earlier_run_kept_is_recalled_and_can_be_forgotten() {
    let mut s = server();
    s.run("C-r a RET");
    assert!(!s.asked.iter().any(|e| matches!(e, Effect::LoadHistory)));
    // Asked for once, when the setting is first on.
    s.eval(r#"(set-setting! "save-history" #t)"#).unwrap();
    s.eval(r#"(set-setting! "history-order" #t)"#).unwrap();
    let loads = |s: &Server| {
        let loads = s.asked.iter();
        loads.filter(|e| matches!(e, Effect::LoadHistory)).count()
    };
    assert_eq!(loads(&s), 1);
    // Nothing is written before what was kept has been taken in.
    s.asked.clear();
    s.send(Event::AutoSave);
    assert!(
        !s.asked
            .iter()
            .any(|e| matches!(e, Effect::KeepHistory { .. }))
    );

    let mut earlier = Answered::new();
    earlier.insert("got".to_owned(), vec!["save".to_owned(), "b".to_owned()]);
    s.send(Event::HistoryLoaded {
        result: Ok(earlier),
    });
    s.run("C-t");
    assert_eq!(offered(&s), ["save", "undo", "redo"]);
    // Recalled behind what has been answered since.
    s.run("M-p");
    assert_eq!(input(&s, A), "ta");
    s.run("M-p");
    assert_eq!(input(&s, A), "save");
    s.run("C-g");
    s.run("C-g");

    s.asked.clear();
    s.send(Event::AutoSave);
    let kept: Vec<&Answered> = s
        .asked
        .iter()
        .filter_map(|effect| match effect {
            Effect::KeepHistory { answers } => Some(answers),
            _ => None,
        })
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0]["got"], ["ta", "save", "b"]);

    s.asked.clear();
    s.run("M-x f o r g e t - h i s t o r y RET");
    assert!(
        s.asked
            .iter()
            .any(|e| matches!(e, Effect::KeepHistory { answers } if answers.is_empty()))
    );
    s.run("C-t");
    assert_eq!(offered(&s), ["undo", "redo", "save"]);
    s.run("C-g C-r M-p");
    assert_eq!(input(&s, A), "t");
}

#[test]
fn a_directory_in_a_file_prompt_is_taken_as_it_is() {
    let mut s = server();
    let open = |s: &mut Server| {
        s.run("C-g C-o");
        list(s);
        s.heard();
    };
    // Nothing is selected, so accepting takes the directory.
    open(&mut s);
    assert_eq!(selected(&s, A), None);
    s.run("RET");
    assert_eq!(s.heard(), ["got /d/"]);
    // The list is moved into from either end, and TAB completes with the first.
    open(&mut s);
    s.run("C-n");
    assert_eq!(selected(&s, A), Some(0));
    open(&mut s);
    s.run("C-p");
    assert_eq!(selected(&s, A), Some(1));
    open(&mut s);
    s.run("TAB");
    assert_eq!(input(&s, A), "/d/same");
    // A name typed selects what matches; having gone into it, RET takes it.
    open(&mut s);
    s.run("s u RET");
    assert_eq!(input(&s, A), "/d/sub/");
    list(&mut s);
    assert_eq!(selected(&s, A), None);
    s.run("RET");
    assert_eq!(s.heard(), ["got /d/sub/"]);
}

#[test]
fn backspace_after_a_slash_removes_the_directory_before_it() {
    let mut s = server();
    s.run("C-o");
    s.enter(A, "sub/déjà");
    let typed = |s: &mut Server, keys: &str| {
        s.run(keys);
        input(s, A)
    };
    // A name being typed is corrected a character at a time.
    assert_eq!(typed(&mut s, "DEL"), "/d/sub/déj");
    assert_eq!(typed(&mut s, "DEL DEL DEL"), "/d/sub/");
    assert_eq!(typed(&mut s, "DEL"), "/d/");
    assert_eq!(typed(&mut s, "DEL"), "/");
    assert_eq!(typed(&mut s, "DEL"), "");
    // A prompt for something else is not for files.
    s.run("C-g C-r");
    s.enter(A, "/x/");
    assert_eq!(typed(&mut s, "DEL"), "t/x");
}

#[test]
fn a_matching_style_that_fails_gives_way_to_words() {
    let mut s = Server::new();
    s.eval(
        "(define-matching-style 'wrong (lambda (typed candidates) (list \"nothing\")))
         (set-setting! 'matching-style 'wrong)",
    )
    .unwrap();
    s.run("M-x s a v e");
    while s.editor.session(A).unwrap().prompt().unwrap().is_loading() {
        s.next_report();
    }
    let said = s.heard();
    assert!(
        said.iter()
            .any(|said| said.starts_with("matching style wrong failed: it offered nothing")),
        "{said:?}"
    );
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    assert!(prompt.matches() > 0);
    // Not a name of Vyne's, and not one nobody defined.
    let taken = s.eval("(define-matching-style 'words (lambda (typed candidates) candidates))");
    assert!(taken.is_err());
    assert!(s.eval("(set-setting! 'matching-style 'nearly)").is_err());
}

#[test]
fn a_secret_prompt_answers_the_command_and_is_kept_nowhere() {
    let mut s = server();
    s.define("used", r#"(message! cx (string-append "len " (number->string (string-length (prompt-answer cx)))))"#);
    s.command(
        "ask-secret",
        "C-s",
        r#"(prompt-secret! cx "Passphrase: " "used")"#,
    );
    s.run("C-s s e c r e t");
    let open = s
        .editor
        .session(A)
        .unwrap()
        .prompt()
        .expect("a prompt is open");
    assert!(open.is_secret());
    s.run("RET");
    assert_eq!(s.heard(), ["len 6"], "the command is run with the answer");
    // The answer joins no history: nothing is offered back for the command.
    s.run("C-s");
    let open = s.editor.session(A).unwrap().prompt().expect("asked again");
    assert_eq!(open.input(), "", "nothing earlier is offered");
}
