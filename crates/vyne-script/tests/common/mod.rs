//! The editor and its scripts, wired as a server wires them.

// Each test program uses a different part of this.
#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use vyne_core::*;
use vyne_script::Runtime;
use vyne_script::steel::steel_vm::engine::Engine;

/// Generous, so that a slow machine fails only when something is stuck.
pub const LIMIT: Duration = Duration::from_secs(60);

pub const A: SessionId = SessionId(1);
pub const B: SessionId = SessionId(2);

/// The editor and its scripts, wired as a server wires them.
pub struct Server {
    pub editor: Editor,
    pub scripts: Runtime,
    pub reports: mpsc::Receiver<Event>,
    /// Lines for the message areas not yet looked at.
    pub said: Vec<(SessionId, String)>,
    /// The effects a server would carry out beyond running scripts and speaking.
    pub asked: Vec<Effect>,
    /// The paths said to have a file when one is to be written there.
    pub there: Vec<PathBuf>,
}

impl Server {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    pub fn with(extend: impl FnMut(&mut Engine) + Send + 'static) -> Self {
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
            asked: Vec::new(),
            there: Vec::new(),
        };
        // The built-in commands and keys are reported by the time the runtime is up.
        server.take_reports();
        for session in [A, B] {
            server.send(Event::SessionStarted {
                session,
                user: session.0,
            });
        }
        server
    }

    /// Gives the core an event and carries out what it asks.
    pub fn send(&mut self, event: Event) {
        for effect in self.editor.handle(event) {
            match effect {
                Effect::RunScript(call) => self.scripts.run(*call),
                Effect::RunBeside(call) => self.scripts.run_beside(*call),
                Effect::MatchLines {
                    request,
                    name,
                    lines,
                } => self.scripts.match_lines(request, name, lines),
                Effect::MatchStyle {
                    request,
                    name,
                    query,
                    candidates,
                } => self.scripts.match_style(request, name, query, candidates),
                Effect::InterruptScript { ticket } => self.scripts.interrupt(ticket),
                Effect::Message { session, text } => self.said.push((session, text)),
                // Searching is done here and now.
                Effect::Search(job) => {
                    let (session, request) = (job.session, job.request);
                    if let Some(report) = job.run(|| false) {
                        self.send(Event::Searched {
                            session,
                            request,
                            report,
                        });
                    }
                }
                Effect::CancelSearch { .. } => {}
                Effect::Complete {
                    request,
                    source,
                    input,
                } => self.scripts.complete(request, source, input),
                Effect::EndSource { source, pending } => self.scripts.end_source(source, pending),
                Effect::RestoreAnswers { answers } => self.scripts.restore_answers(answers),
                Effect::RestoreDefaults { defaults } => self.scripts.restore_defaults(defaults),
                // So is looking at a path that is to be written to.
                Effect::FindFile { request, path } => {
                    let exists = self.there.contains(&path);
                    let result = Ok(Found { path, exists });
                    self.send(Event::FileFound { request, result });
                }
                Effect::NotDefined { error } => panic!("{error}"),
                Effect::NotBound { error } => panic!("{error}"),
                other => self.asked.push(other),
            }
        }
    }

    /// Takes one report, waiting for it, which a run beside typing sends in its own
    /// time.
    pub fn next_report(&mut self) {
        let report = self.reports.recv_timeout(LIMIT).expect("a script answers");
        self.send(report);
    }

    /// Takes reports until no session waits for a script.
    pub fn settle(&mut self) {
        while [A, B].into_iter().any(|session| self.waiting(session)) {
            let report = self.reports.recv_timeout(LIMIT).expect("a script answers");
            self.send(report);
        }
    }

    pub fn waiting(&self, session: SessionId) -> bool {
        let state = self.editor.session(session);
        state.is_some_and(|state| state.running_command().is_some())
    }

    /// Evaluates code, and passes on the commands it defines.
    pub fn eval(&mut self, code: &str) -> Result<(), String> {
        let (sender, done) = mpsc::channel();
        self.scripts.evaluate(code.to_owned(), move |result| {
            sender.send(result).unwrap();
        });
        let result = done.recv_timeout(LIMIT).expect("the code ends");
        self.take_reports();
        result
    }

    /// Takes the reports that have already arrived.
    pub fn take_reports(&mut self) {
        while let Ok(report) = self.reports.try_recv() {
            self.send(report);
        }
    }

    /// Defines a command with this body.
    pub fn define(&mut self, name: &str, body: &str) {
        self.eval(&format!(
            "(define-command \"{name}\" \"test\" \"A command of a test.\" \"({name} cx)\"
               (lambda (cx) {body}))"
        ))
        .unwrap();
    }

    /// Defines a command with this body, and binds it to a key.
    pub fn command(&mut self, name: &str, key: &str, body: &str) {
        self.define(name, body);
        self.editor.keymap_mut().bind(key, name).unwrap();
    }

    pub fn press(&mut self, session: SessionId, keys: &str) {
        for key in Key::sequence(keys).unwrap() {
            self.send(Event::Key { session, key });
        }
    }

    pub fn enter(&mut self, session: SessionId, text: &str) {
        let text = text.to_owned();
        self.send(Event::Text { session, text });
    }

    pub fn open(&mut self, session: SessionId, path: &str, contents: &str) {
        open(&mut self.editor, session, path, contents);
    }

    pub fn run(&mut self, keys: &str) {
        self.press(A, keys);
        self.settle();
    }

    pub fn text(&self) -> String {
        let window = self.editor.session(A).unwrap().window();
        let open = self.editor.buffer(window.buffer).unwrap();
        open.buffer().text().to_string()
    }

    pub fn selection(&self) -> Vec<(usize, usize)> {
        let window = self.editor.session(A).unwrap().window();
        let buffer = self.editor.buffer(window.buffer).unwrap().buffer();
        let ranges = buffer.selection(window.view).unwrap().ranges().iter();
        ranges.map(|r| (r.anchor, r.head)).collect()
    }

    pub fn heard(&mut self) -> Vec<String> {
        self.said.drain(..).map(|(_, text)| text).collect()
    }
}

/// A directory with files that each hold their first name, removed afterwards.
pub struct Directory(pub PathBuf);

impl Directory {
    pub fn with(test: &str, files: &[&str]) -> Self {
        let name = format!("vyne-{}-{test}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        let directory = Self(fs::canonicalize(path).unwrap());
        for file in files {
            let path = directory.0.join(file);
            fs::create_dir_all(path.parent().expect("it is inside")).unwrap();
            fs::write(path, file).unwrap();
        }
        directory
    }

    /// The names there are, each with what it holds.
    pub fn holds(&self) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let held = fs::read_to_string(entry.path()).unwrap_or_default();
                format!("{}={held}", entry.file_name().display())
            })
            .collect();
        found.sort();
        found
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Takes what tasks report until this is so.
pub fn until(s: &mut Server, done: impl Fn(&Server) -> bool) {
    s.settle();
    while !done(s) {
        s.next_report();
        s.settle();
    }
}

pub fn said(s: &mut Server, wanted: &str) {
    let heard = s.heard();
    assert!(heard.iter().any(|line| line.contains(wanted)), "{heard:?}");
}

/// Opens a file for a session, answering the read, if one is needed, with
/// `contents`.
pub fn open(editor: &mut Editor, session: SessionId, path: &str, contents: &str) {
    open_with(editor, session, path, contents, None);
}

/// As `open`, and the read also finds the text an earlier run kept, if given.
pub fn open_with(
    editor: &mut Editor,
    session: SessionId,
    path: &str,
    contents: &str,
    kept: Option<&str>,
) {
    let effects = editor.handle(Event::OpenFile {
        session,
        path: path.into(),
    });
    // A search under way may ask for more of itself at the same time.
    let asked: Vec<&Effect> = effects
        .iter()
        .filter(|effect| !matches!(effect, Effect::Search(_)))
        .collect();
    let request = match asked[..] {
        [] => return,
        [&Effect::ReadFile { request, .. }] => request,
        _ => panic!("{effects:?}"),
    };
    let (text, format) = decode(contents.as_bytes()).unwrap();
    let result = Ok(Loaded {
        path: path.into(),
        recovery: kept.map(|kept| decode(kept.as_bytes()).unwrap().0),
        file: Some(LoadedFile {
            text,
            format,
            stamp: FileStamp::of(contents.as_bytes()),
        }),
    });
    editor.handle(Event::FileRead { request, result });
}
