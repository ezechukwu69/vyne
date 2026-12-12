//! Commands written in Scheme, run for the core as a server would.

use crate::common;

use std::sync::mpsc;

use common::*;
use vyne_core::*;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;

#[test]
fn a_scheme_command_edits_selects_and_speaks() {
    let mut s = Server::new();
    s.command(
        "wrap",
        "C-t",
        "(begin
           (replace! cx (buffer-size cx) (buffer-size cx) \")\")
           (replace! cx 0 0 \"(\")
           (select! cx (list (list 1 (+ 1 (buffer-size cx)))) 0)
           (message! cx (string-append \"wrapped \" (buffer-name cx))))",
    );
    s.enter(A, "ab");
    s.run("C-t");
    assert_eq!(s.text(), "(ab)");
    assert_eq!(s.selection(), [(1, 3)]);
    assert_eq!(s.heard(), ["wrapped *scratch*"]);
    s.run("C-/");
    assert_eq!(s.text(), "ab");
}

#[test]
fn a_command_reads_the_text_it_was_given() {
    let mut s = Server::new();
    s.command(
        "report",
        "C-t",
        "(for-each (lambda (value) (message! cx (to-string value)))
           (list (command-name cx) (typed-text cx) (buffer-path cx) (buffer-size cx)
                 (buffer-substring cx 0 3) (selections cx) (primary-selection cx)
                 (next-grapheme cx 1) (previous-grapheme cx 3) (line-count cx)
                 (line-at cx 4) (line-start cx 1) (line-end cx 0)))",
    );
    s.enter(A, "aé\nxyz");
    s.run("C-t");
    assert_eq!(
        s.heard(),
        [
            "report", "#false", "#false", "7", "aé", "((7 7))", "0", "3", "1", "2", "1", "4", "3"
        ]
    );
}

#[test]
fn edits_use_the_positions_given_in_any_order() {
    let mut s = Server::new();
    s.command(
        "shuffle",
        "C-t",
        "(begin
           (replace! cx 4 6 \"EF\")
           (replace! cx 4 4 \"|\")
           (replace! cx 2 2 \"1\")
           (replace! cx 0 2 \"AB\")
           (replace! cx 2 2 \"2\"))",
    );
    s.enter(A, "abcdef");
    s.run("C-t");
    assert_eq!(s.text(), "AB12cd|EF");

    s.command(
        "clash",
        "C-o",
        "(begin (replace! cx 0 3 \"x\") (replace! cx 2 4 \"y\") (message! cx \"no\"))",
    );
    s.run("C-o");
    assert_eq!(s.text(), "AB12cd|EF");
    assert_eq!(s.heard(), ["clash: two of its edits overlap"]);
}

#[test]
fn mistakes_change_nothing_and_are_explained() {
    let mistakes = [
        ("(buffer-substring cx -1 2)", "-1 is negative"),
        ("(buffer-substring cx 0 99)", "past the end"),
        ("(buffer-substring cx 1 0)", "reversed"),
        ("(replace! cx 0 2 \"x\")", "inside a character"),
        ("(line-start cx 5)", "there is no line 5"),
        ("(select! cx (list (list 1)) 0)", "an anchor and a head"),
        ("(select! cx (list (list 0 0)) 3)", "primary selection"),
        ("(select! cx (list) 0)", "primary selection"),
        ("(select! cx (list (list 0 99)) 0)", "did nothing"),
        ("(buffer-substring cx \"a\" 2)", ""),
        ("(replace! 5 0 0 \"x\")", ""),
        ("(vector-ref (vector) 0)", ""),
        ("(error \"my own\")", "my own"),
        ("(car (list))", ""),
    ];
    let mut s = Server::new();
    s.enter(A, "aé");
    for (number, (body, expected)) in mistakes.iter().enumerate() {
        let name = format!("mistake-{number}");
        let body = format!("(begin (replace! cx 0 0 \"!\") (message! cx \"no\") {body})");
        s.command(
            &name,
            &format!("C-c z {}", char::from(b'a' + number as u8)),
            &body,
        );
        s.run(&format!("C-c z {}", char::from(b'a' + number as u8)));
        let heard = s.heard();
        let [ref said] = heard[..] else {
            panic!("{body}: {heard:?}");
        };
        assert!(said.starts_with(&name), "{body}: {said}");
        assert!(said.contains(expected), "{body}: {said}");
        assert_eq!(s.text(), "aé", "{body}");
    }
    s.press(A, "!");
    assert_eq!(s.text(), "aé!");
}

#[test]
fn a_context_is_no_use_after_its_command() {
    let mut s = Server::new();
    s.eval("(define kept #f)").unwrap();
    s.command("keep", "C-t", "(set! kept cx)");
    s.command("reuse", "C-o", "(replace! kept 0 0 \"x\")");
    s.run("C-t");
    s.run("C-o");
    let heard = s.heard();
    assert!(heard[0].contains("this command has ended"), "{heard:?}");
    assert_eq!(s.text(), "");
}

#[test]
fn defining_again_replaces_a_command() {
    let mut s = Server::new();
    s.command("which", "C-t", "(message! cx \"first\")");
    s.run("C-t");
    s.eval(
        "(define-command \"which\" \"test\" \"Again.\" \"(which cx)\"
           (lambda (cx) (message! cx \"second\")))",
    )
    .unwrap();
    s.run("C-t");
    assert_eq!(s.heard(), ["first", "second"]);
    assert_eq!(
        s.editor.registry().get("which").unwrap().description,
        "Again."
    );
}

#[test]
fn a_command_can_define_a_command() {
    let mut s = Server::new();
    s.command(
        "make",
        "C-t",
        "(define-command \"made\" \"test\" \"Made.\" \"(made cx)\"
           (lambda (cx) (message! cx \"made\")))",
    );
    s.editor.keymap_mut().bind("C-o", "made").unwrap();
    // A key waiting for the first command finds the second.
    s.press(A, "C-t C-o");
    s.settle();
    assert_eq!(s.heard(), ["made"]);
}

#[test]
fn a_built_in_command_can_be_replaced() {
    let mut s = Server::new();
    s.eval(
        "(define-command \"self-insert-command\" \"editing\" \"Type twice.\" \"(x cx)\"
           (lambda (cx)
             (define at (list-ref (list-ref (selections cx) 0) 1))
             (replace! cx at at (string-append (typed-text cx) (typed-text cx)))))",
    )
    .unwrap();
    s.press(A, "a b");
    s.settle();
    assert_eq!(s.text(), "aabb");
    // Pasted line breaks reach the script as the buffer keeps them.
    s.enter(A, "\r\n");
    s.settle();
    assert_eq!(s.text(), "aabb\n\n");
}

#[test]
fn actions_reach_the_editor() {
    let mut s = Server::new();
    s.command("oops", "C-t", "(undo! cx)");
    s.command("again", "C-o", "(redo! cx)");
    s.command("go", "C-v", "(begin (save! cx) (disconnect! cx))");
    s.enter(A, "one");
    s.run("C-t");
    assert_eq!(s.text(), "");
    s.run("C-o");
    assert_eq!(s.text(), "one");
    s.run("C-v");
    assert_eq!(s.heard(), ["*scratch* has no file to save to"]);
}

#[test]
fn definitions_without_documentation_are_refused() {
    let mut s = Server::new();
    let parts = ["\"n\"", "\"c\"", "\"D.\"", "\"(n cx)\""];
    for blank in 0..parts.len() {
        let mut given = parts;
        given[blank] = "\" \"";
        let code = format!("(define-command {} (lambda (cx) 1))", given.join(" "));
        let error = s.eval(&code).unwrap_err();
        assert!(error.contains("needs a "), "{code}: {error}");
    }
    let error = s
        .eval(&format!("(define-command {} 5)", parts.join(" ")))
        .unwrap_err();
    assert!(error.contains("needs a procedure"), "{error}");
    // A name nothing defines is found before the command is.
    let code = format!(
        "(define-command {} (lambda (cx) (no-such-function)))",
        parts.join(" ")
    );
    let error = s.eval(&code).unwrap_err();
    assert!(error.contains("no-such-function"), "{error}");
    assert!(s.editor.registry().get("n").is_none());
    assert!(s.scripts.documentation().iter().all(|f| f.name != "n"));

    let error = s.eval("(bind-key \"nonsense-\" \"undo\")").unwrap_err();
    assert!(error.contains("nonsense-"), "{error}");

    // A refused definition leaves the command there was.
    s.command("kept", "C-t", "(message! cx \"old\")");
    s.eval(
        "(define-command \"kept\" \"test\" \"\" \"(kept cx)\" (lambda (cx) (message! cx \"new\")))",
    )
    .unwrap_err();
    s.run("C-t");
    assert_eq!(s.heard(), ["old"]);
}

#[test]
fn a_command_that_never_ends_holds_up_only_scripts_until_quit() {
    let (started, running) = mpsc::channel();
    let mut s = Server::with(move |engine| {
        let started = std::sync::Mutex::new(started.clone());
        engine.register_fn("started!", move || {
            let _ = started.lock().unwrap().send(());
        });
    });
    s.command("forever", "C-t", "(begin (started!) (let spin () (spin)))");
    s.command("hello", "C-o", "(message! cx \"hello\")");
    s.press(A, "C-t");
    running.recv_timeout(LIMIT).unwrap();
    // The other session types at once, but its script command has to wait.
    s.press(B, "h i C-o");
    assert_eq!(s.text(), "hi");
    assert!(s.waiting(B));
    s.press(A, "C-g");
    assert_eq!(s.heard(), ["Quit"]);
    s.settle();
    assert_eq!(s.heard(), ["hello"]);
}

#[test]
fn ending_a_session_stops_its_command() {
    let (started, running) = mpsc::channel();
    let mut s = Server::with(move |engine| {
        let started = std::sync::Mutex::new(started.clone());
        engine.register_fn("started!", move || {
            let _ = started.lock().unwrap().send(());
        });
    });
    s.command("forever", "C-t", "(begin (started!) (let spin () (spin)))");
    s.command("hello", "C-o", "(message! cx \"hello\")");
    s.press(A, "C-t");
    running.recv_timeout(LIMIT).unwrap();
    s.send(Event::SessionEnded { session: A });
    s.press(B, "C-o");
    s.settle();
    assert_eq!(s.heard(), ["hello"]);
}

#[test]
fn after_a_panic_the_engine_is_new_and_still_works() {
    let mut s = Server::with(|engine| {
        engine.register_fn("explode!", || -> usize { panic!("a test panics") });
    });
    s.eval("(%document! \"mine\" \"test\" \"\" \"A function of a test.\" \"(mine)\")")
        .unwrap();
    s.command("boom", "C-t", "(explode!)");
    s.command("hello", "C-o", "(message! cx \"hello\")");
    s.run("C-t");
    assert_eq!(
        s.heard(),
        ["boom: the script runtime failed and was restarted"]
    );
    s.run("C-o");
    let heard = s.heard();
    assert!(heard[0].contains("no longer has the command"), "{heard:?}");
    // Help does not describe what went with the old engine.
    assert!(s.scripts.documentation().iter().all(|f| f.name != "mine"));
    s.command("later", "C-v", "(message! cx \"back\")");
    s.run("C-v");
    assert_eq!(s.heard(), ["back"]);
}

/// What Vyne defines or registers is there to be called, whether its name begins with
/// `%` or not, so help has to describe it.
#[test]
fn every_function_vyne_defines_is_documented() {
    let mut s = Server::new();
    let documented = s.scripts.documentation();
    let scheme = [
        include_str!("../src/prelude.scm"),
        include_str!("../src/theme.scm"),
        include_str!("../src/commands.scm"),
        include_str!("../src/internal.scm"),
    ];
    let mut names = Vec::new();
    for line in scheme.iter().flat_map(|source| source.lines()) {
        if let Some(rest) = line.strip_prefix("(struct ") {
            // The constructor, the test of the kind, and a reader for each field.
            let mut parts = rest.split([' ', '(', ')']).filter(|part| !part.is_empty());
            let name = parts.next().expect("a structure has a name");
            names.extend([name.to_owned(), format!("{name}?")]);
            names.extend(parts.map(|field| format!("{name}-{field}")));
            continue;
        }
        let forms = ["(define ", "(define-syntax "];
        if let Some(rest) = forms.iter().find_map(|form| line.strip_prefix(form)) {
            let name = rest.trim_start_matches('(').split([' ', ')']).next();
            names.push(name.expect("a split gives at least one part").to_owned());
        }
    }
    // The helpers are registered together with their documentation; these are not.
    let rust = [
        include_str!("../src/runtime.rs"),
        include_str!("../src/style.rs"),
        include_str!("../src/tasks.rs"),
        include_str!("../src/directories.rs"),
    ];
    for source in rust {
        for call in source.split("register_fn(").skip(1) {
            let name = call.trim_start().strip_prefix('"');
            let name = name.expect("a function is registered under a name written out");
            names.push(name.split('"').next().expect("a closing quote").to_owned());
        }
    }
    let mut functions = 0;
    for name in names {
        // A value that cannot be called needs no help.
        let value = format!("(unless (function? {name}) (error \"a value\"))");
        if let Err(error) = s.eval(&value) {
            assert!(error.contains("a value"), "{name}: {error}");
            continue;
        }
        functions += 1;
        let found = documented.iter().any(|function| function.name == name);
        assert!(found, "{name} has no documentation");
    }
    assert!(functions > 55, "only {functions} functions were found");
}

/// Every example in help runs, in a command, against some text.
#[test]
fn every_documented_example_runs() {
    let mut s = Server::new();
    let functions = s.scripts.documentation();
    assert!(functions.len() > 20);
    s.enter(A, "one\ntwo\n");
    s.define("back-to-the-text", "(display-buffer cx \"*scratch*\")");
    let mut failures = Vec::new();
    for (number, function) in functions.iter().enumerate() {
        // It is a form of the top level, not something a command can contain.
        if function.name == "define-documented" {
            s.eval(&function.example).unwrap();
            continue;
        }
        let name = format!("example-{number}");
        let defined = s.eval(&format!(
            "(define-command \"{name}\" \"test\" \"A command of a test.\" \"({name} cx)\"
               (lambda (cx) {}))",
            function.example
        ));
        if let Err(error) = defined {
            failures.push(format!("{}: {error}", function.name));
            continue;
        }
        s.send(Event::Invoke {
            session: A,
            command: name.clone(),
        });
        s.settle();
        // Out of any prompt the example opened, so that the next sees the text.
        s.press(A, "C-g");
        // And back to the text, from help or whatever else the example showed.
        s.send(Event::Invoke {
            session: A,
            command: "back-to-the-text".to_owned(),
        });
        s.settle();
        let failed: Vec<String> = s
            .heard()
            .into_iter()
            .filter(|said| said.starts_with(&name))
            .collect();
        // The agents' need an agent, its files and its program, none of them here.
        let needs_an_agent = function.category == "agents"
            // Nor is there a process Vyne started to stop.
            || failed.iter().all(|said| said.contains("Vyne did not start that process"));
        if !failed.is_empty() && !needs_an_agent {
            failures.push(format!("{}: {failed:?}", function.name));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The candidates of A's prompt, each as its text and note.
fn offered(s: &Server) -> Vec<(String, String)> {
    let prompt = s.editor.session(A).unwrap().prompt().expect("a prompt");
    let candidates = prompt.candidates_from(0);
    candidates
        .map(|candidate| (candidate.text.clone(), candidate.note.clone()))
        .collect()
}

fn names(s: &Server) -> Vec<String> {
    offered(s).into_iter().map(|(text, _)| text).collect()
}

fn label_and_input(s: &Server) -> Option<(String, String)> {
    let prompt = s.editor.session(A).unwrap().prompt()?;
    Some((prompt.label().to_owned(), prompt.input()))
}

#[test]
fn internal_commands_are_run_by_code_and_offered_to_nobody() {
    let mut s = Server::new();
    s.command("%probe-inside", "C-c I", "(message! cx \"inside\")");
    s.command(
        "probe-call-it",
        "C-c J",
        "(run-command! cx \"%probe-inside\")",
    );
    s.run("C-c J");
    assert_eq!(s.heard(), ["inside"]);
    s.run("M-x");
    assert!(
        !names(&s).iter().any(|name| name.starts_with('%')),
        "{:?}",
        names(&s)
    );
    s.enter(A, "%probe");
    s.settle();
    assert!(
        !names(&s).iter().any(|name| name.starts_with('%')),
        "{:?}",
        names(&s)
    );
}

#[test]
fn a_macro_does_not_take_an_internal_name() {
    let mut s = Server::new();
    s.run("C-x ( a C-x )");
    s.run("C-x C-k n");
    s.run("% m i n e RET");
    assert_eq!(
        s.heard().last().map(String::as_str),
        Some("Names beginning with % are Vyne's own")
    );
}

#[test]
fn what_an_off_evil_does_is_offered_after_the_rest() {
    let mut s = Server::new();
    s.run("M-x");
    s.enter(A, "comment");
    s.settle();
    let names = names(&s);
    let place = |wanted: &str| names.iter().position(|name| name == wanted);
    let (plain, evil) = (place("toggle-comment"), place("evil-comment"));
    assert!(plain.is_some() && plain < evil, "{names:?}");
}

#[test]
fn any_command_offered_to_users_is_run_by_name() {
    let mut s = Server::new();
    s.enter(A, "ab");
    s.run("C-a M-x");
    assert_eq!(label_and_input(&s), Some(("M-x ".into(), String::new())));
    let offered = offered(&s);
    let note = |name: &str| {
        let found = offered.iter().find(|(text, _)| text == name);
        found.map(|(_, note)| note.as_str())
    };
    assert_eq!(
        note("undo"),
        Some("editing: Undo your latest change in this buffer.")
    );
    // Typing and a prompt's own keys are no use picked from a list.
    assert_eq!(note("self-insert-command"), None);
    assert_eq!(note("minibuffer-accept"), None);
    s.enter(A, "end-of-buf");
    s.run("RET");
    assert_eq!(label_and_input(&s), None);
    assert_eq!(s.selection(), [(2, 2)]);

    // One that asks something asks it.
    s.run("M-x");
    s.enter(A, "switch-to-buffer");
    s.run("RET");
    assert_eq!(label_and_input(&s).unwrap().0, "Switch to buffer: ");
}

#[test]
fn a_prompt_has_no_neighbouring_buffer() {
    let mut s = Server::new();
    s.run("M-x C-x <right>");
    assert_eq!(s.heard(), ["A prompt has no neighbouring buffer"]);
    assert!(label_and_input(&s).is_some());
}

#[test]
fn buffers_are_switched_by_name_the_current_one_offered_last() {
    let mut s = Server::new();
    s.open(A, "/d/one", "1");
    s.run("C-x b");
    assert_eq!(names(&s), ["*scratch*", "*messages*", "one"]);
    s.run("RET");
    assert_eq!(s.text(), "");
    s.run("C-x b");
    assert_eq!(names(&s).last().unwrap(), "*scratch*");
    s.enter(A, "one");
    s.run("RET");
    assert_eq!(s.text(), "1");
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn a_tilde_goes_home_in_file_prompts_unless_given_an_argument() {
    let mut s = Server::new();
    s.editor.set_home(std::path::Path::new("/home/me"));
    for asking in ["C-x C-f", "C-x C-w"] {
        s.run(asking);
        s.run("~ /");
        assert_eq!(label_and_input(&s).unwrap().1, "/home/me/", "{asking}");
        // As the user page says to type one.
        s.run("a M-1 ~");
        assert_eq!(label_and_input(&s).unwrap().1, "/home/me/a~", "{asking}");
        s.run("C-u 1 ~");
        assert_eq!(label_and_input(&s).unwrap().1, "/home/me/a~~", "{asking}");
        s.run("C-g");
    }
    s.run("M-x");
    s.run("~ /");
    assert_eq!(label_and_input(&s).unwrap().1, "~/");
}

#[test]
fn files_are_found_from_the_directory_of_the_buffer() {
    let mut s = Server::new();
    s.run("C-x C-f");
    assert_eq!(
        label_and_input(&s),
        Some(("Find file: ".into(), "/".into()))
    );
    s.run("C-g");
    s.open(A, "/d/one", "1");
    s.asked.clear();
    s.run("C-x C-f");
    assert_eq!(label_and_input(&s).unwrap().1, "/d/");
    // The directory is listed, and Git asked what has changed in it.
    let [
        Effect::ListDirectory { request, ref path },
        Effect::MarkDirectory { .. },
    ] = s.asked[..]
    else {
        panic!("{:?}", s.asked);
    };
    assert_eq!(path.to_str(), Some("/d/"));
    let entries = vec![DirEntry {
        name: "two".to_owned(),
        directory: false,
        ..DirEntry::default()
    }];
    s.send(Event::DirectoryListed {
        request,
        result: Ok(entries),
    });
    s.asked.clear();
    s.run("C-n RET");
    let read = s.asked.iter().find_map(|effect| match effect {
        Effect::ReadFile { path, .. } => path.to_str(),
        _ => None,
    });
    assert_eq!(read, Some("/d/two"), "{:?}", s.asked);
}

#[test]
fn a_command_asks_with_candidates_of_its_own() {
    let mut s = Server::new();
    s.command(
        "colour",
        "C-t",
        "(if (prompt-answer cx)
             (message! cx (prompt-answer cx))
             (prompt! cx \"Colour: \" \"colour\" (list \"red\" (list \"blue\" \"calm\"))))",
    );
    s.run("C-t");
    let expected = [("red", ""), ("blue", "calm")];
    assert_eq!(
        offered(&s),
        expected.map(|(text, note)| (text.to_owned(), note.to_owned()))
    );
    s.run("C-n RET");
    assert_eq!(s.heard(), ["blue"]);

    s.command(
        "wrong",
        "C-o",
        "(prompt! cx \"Colour: \" \"colour\" (list (list \"a\" \"b\" \"c\" \"d\" \"e\" \"1\" \"g\" \"h\" \"i\")))",
    );
    s.run("C-o");
    let heard = s.heard();
    assert!(heard[0].contains("a candidate is a text"), "{heard:?}");
    assert_eq!(label_and_input(&s), None);

    s.command("far", "C-v", "(open-file! cx \"near\")");
    s.run("C-v");
    let heard = s.heard();
    assert!(heard[0].contains("not an absolute path"), "{heard:?}");
}

#[test]
fn keys_are_bound_for_prompts_alone() {
    let mut s = Server::new();
    s.eval("(bind-key-in \"minibuffer\" \"C-j\" \"minibuffer-accept\")")
        .unwrap();
    s.run("C-j");
    assert_eq!(s.heard(), ["C-j is undefined"]);
    s.run("C-x b C-j");
    assert_eq!(label_and_input(&s), None);
    assert_eq!(s.heard(), Vec::<String>::new());
    let error = s.eval("(bind-key-in \"minibuffer\" \"nonsense\" \"undo\")");
    assert!(error.is_err(), "{error:?}");
}

#[test]
fn defining_a_function_again_changes_what_calls_it() {
    let mut s = Server::new();
    s.eval("(define (word) \"one\") (define (caller) (word))")
        .unwrap();
    s.command("say", "C-t", "(message! cx (caller))");
    let said = |s: &mut Server| {
        s.run("C-t");
        s.heard()
    };
    assert_eq!(said(&mut s), ["one"]);
    s.eval("(define (word) \"two\")").unwrap();
    assert_eq!(said(&mut s), ["two"]);
    s.eval("(define (caller) \"three\")").unwrap();
    assert_eq!(said(&mut s), ["three"]);
    // A definition that fails leaves what was there.
    assert!(s.eval("(define caller (car 1))").is_err());
    assert_eq!(said(&mut s), ["three"]);
    // Code that fails part of the way keeps what it defined before.
    assert!(s.eval("(define (word) \"four\") (error \"late\")").is_err());
    s.eval("(define (caller) (word))").unwrap();
    assert_eq!(said(&mut s), ["four"]);
    // Vyne's own functions are replaced in the same way.
    s.eval("(define (%upcase cx text) \"X\")").unwrap();
    s.enter(A, "ab");
    s.run("M-b M-u");
    assert_eq!(s.text(), "X");
}

#[test]
fn rex_sessions_are_read_from_its_listing() {
    let mut s = Server::new();
    s.command(
        "rex-rows",
        "C-c 9",
        r#"(message! cx (to-string (%rex-parse "LABEL                 ID\nlog-request-user      7a2cc2\ndotploy-scaffold      4197ce\n")))"#,
    );
    s.run("C-c 9");
    let heard = s.heard();
    assert_eq!(heard.len(), 1, "{heard:?}");
    for wanted in [
        "log-request-user (7a2cc2)",
        "\"7a2cc2\"",
        "dotploy-scaffold (4197ce)",
    ] {
        assert!(heard[0].contains(wanted), "{wanted} in {}", heard[0]);
    }
    assert!(!heard[0].contains("LABEL"), "{}", heard[0]);
}

#[test]
fn language_health_lists_debuggers_and_grammars() {
    let mut s = Server::new();
    s.enter(A, "");
    s.run("M-x l a n g u a g e - h e a l t h RET");
    let said = s.text();
    let row = |name: &str| {
        said.lines()
            .find(|line| line.starts_with(&format!("{name} ")))
            .unwrap_or_else(|| panic!("no {name}: {said}"))
    };
    assert!(row("rust").contains("built in"), "{said}");
    assert!(row("rust").contains("rust-analyzer"), "{said}");
    assert!(row("rust").contains("debug: "), "{said}");
    // The tests do not fetch grammars.
    assert!(row("zig").contains("not built"), "{said}");
}
