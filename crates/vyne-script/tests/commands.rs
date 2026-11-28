//! Commands written in Scheme, run for the core as a server would.

use std::sync::mpsc;
use std::time::Duration;

use vyne_core::*;
use vyne_script::Runtime;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;

/// Generous, so that a slow machine fails only when something is stuck.
const LIMIT: Duration = Duration::from_secs(60);

const A: SessionId = SessionId(1);
const B: SessionId = SessionId(2);

/// The editor and its scripts, wired as a server wires them.
struct Server {
    editor: Editor,
    scripts: Runtime,
    reports: mpsc::Receiver<Event>,
    /// Lines for the message areas not yet looked at.
    said: Vec<(SessionId, String)>,
}

impl Server {
    fn new() -> Self {
        Self::with(|_| {})
    }

    fn with(
        extend: impl FnMut(&mut vyne_script::steel::steel_vm::engine::Engine) + Send + 'static,
    ) -> Self {
        let (sender, reports) = mpsc::channel();
        let scripts = Runtime::spawn_with(extend, move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
        let mut server = Self {
            editor: Editor::new(),
            scripts,
            reports,
            said: Vec::new(),
        };
        for session in [A, B] {
            server.send(Event::SessionStarted {
                session,
                user: session.0,
            });
        }
        server
    }

    /// Gives the core an event and carries out what it asks.
    fn send(&mut self, event: Event) {
        for effect in self.editor.handle(event) {
            match effect {
                Effect::RunScript(call) => self.scripts.run(*call),
                Effect::InterruptScript { ticket } => self.scripts.interrupt(ticket),
                Effect::Message { session, text } => self.said.push((session, text)),
                Effect::NotDefined { error } => panic!("{error}"),
                _ => {}
            }
        }
    }

    /// Takes reports until no session waits for a script.
    fn settle(&mut self) {
        while [A, B].into_iter().any(|session| self.waiting(session)) {
            let report = self.reports.recv_timeout(LIMIT).expect("a script answers");
            self.send(report);
        }
    }

    fn waiting(&self, session: SessionId) -> bool {
        let state = self.editor.session(session);
        state.is_some_and(|state| state.running_command().is_some())
    }

    /// Evaluates code, and passes on the commands it defines.
    fn eval(&mut self, code: &str) -> Result<(), String> {
        let (sender, done) = mpsc::channel();
        self.scripts.evaluate(code.to_owned(), move |result| {
            sender.send(result).unwrap();
        });
        let result = done.recv_timeout(LIMIT).expect("the code ends");
        while let Ok(report) = self.reports.try_recv() {
            self.send(report);
        }
        result
    }

    /// Defines a command with this body.
    fn define(&mut self, name: &str, body: &str) {
        self.eval(&format!(
            "(define-command \"{name}\" \"test\" \"A command of a test.\" \"({name} cx)\"
               (lambda (cx) {body}))"
        ))
        .unwrap();
    }

    /// Defines a command with this body, and binds it to a key.
    fn command(&mut self, name: &str, key: &str, body: &str) {
        self.define(name, body);
        self.editor.keymap_mut().bind(key, name).unwrap();
    }

    fn press(&mut self, session: SessionId, keys: &str) {
        for key in Key::sequence(keys).unwrap() {
            self.send(Event::Key { session, key });
        }
    }

    fn enter(&mut self, session: SessionId, text: &str) {
        let text = text.to_owned();
        self.send(Event::Text { session, text });
    }

    fn run(&mut self, keys: &str) {
        self.press(A, keys);
        self.settle();
    }

    fn text(&self) -> String {
        let window = self.editor.session(A).unwrap().window();
        let open = self.editor.buffer(window.buffer).unwrap();
        open.buffer().text().to_string()
    }

    fn selection(&self) -> Vec<(usize, usize)> {
        let window = self.editor.session(A).unwrap().window();
        let buffer = self.editor.buffer(window.buffer).unwrap().buffer();
        let ranges = buffer.selection(window.view).unwrap().ranges().iter();
        ranges.map(|r| (r.anchor, r.head)).collect()
    }

    fn heard(&mut self) -> Vec<String> {
        self.said.drain(..).map(|(_, text)| text).collect()
    }
}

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
    s.press(A, "C-/");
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
            &format!("C-c {}", char::from(b'a' + number as u8)),
            &body,
        );
        s.run(&format!("C-c {}", char::from(b'a' + number as u8)));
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
    assert!(s.scripts.documentation().iter().all(|f| f.name != "boom"));
    s.command("later", "C-v", "(message! cx \"back\")");
    s.run("C-v");
    assert_eq!(s.heard(), ["back"]);
}

/// Every example in help runs, in a command, against some text.
#[test]
fn every_documented_example_runs() {
    let mut s = Server::new();
    let functions = s.scripts.documentation();
    assert!(functions.len() > 20);
    s.enter(A, "one\ntwo\n");
    for (number, function) in functions.iter().enumerate() {
        let name = format!("example-{number}");
        s.define(&name, &function.example);
        s.send(Event::Invoke {
            session: A,
            command: name.clone(),
        });
        s.settle();
        let failed: Vec<String> = s
            .heard()
            .into_iter()
            .filter(|said| said.starts_with(&name))
            .collect();
        assert!(failed.is_empty(), "{}: {failed:?}", function.name);
    }
}
