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
    /// The Board windows asked for, each with its project if one was named.
    pub boards: Vec<Option<String>>,
    /// The effects a server would carry out beyond running scripts and speaking.
    pub asked: Vec<Effect>,
    /// The paths said to have a file when one is to be written there.
    pub there: Vec<PathBuf>,
    /// Whether the status line's procedures are run. Otherwise their runs end at once,
    /// so that no test hears from them that does not ask to.
    pub status: bool,
}

impl Server {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    pub fn with(extend: impl FnMut(&mut Engine) + Send + 'static) -> Self {
        // Nothing a test runs, examples among them, writes to the user's own state.
        let state = std::env::temp_dir().join(format!("vyne-script-state-{}", std::process::id()));
        vyne_core::keep_state_in(state);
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
            boards: Vec::new(),
            asked: Vec::new(),
            there: Vec::new(),
            status: false,
        };
        // The built-in commands and keys are reported by the time the runtime is up.
        server.take_reports();
        for session in [A, B] {
            server.send(Event::SessionStarted {
                session,
                user: session.0,
            });
        }
        // Not the projects' hook, which would remember the repository the tests are
        // in with the user's own state.
        server
            .eval("(remove-hook! \"file-opened-hook\" \"projects\")")
            .unwrap();
        // Nor grammars fetched for the files tests open.
        server.eval("(set-setting! 'grammar-fetching #f)").unwrap();
        server
    }

    /// Gives the core an event and carries out what it asks.
    pub fn send(&mut self, event: Event) {
        for effect in self.editor.handle(event) {
            match effect {
                Effect::RunScript(call) => self.scripts.run(*call),
                Effect::RunBeside(call) if self.status || call.command != STATUS_HOOK => {
                    self.scripts.run_beside(*call)
                }
                Effect::RunBeside(call) => self.send(Event::ScriptDone {
                    ticket: call.ticket,
                    result: Ok(ScriptOutcome::default()),
                }),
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
                Effect::OpenBoard { project, .. } => self.boards.push(project),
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
                // So is parsing.
                Effect::Parse(job) => {
                    let (request, buffer, tree) = (job.request, job.buffer, job.run());
                    self.send(Event::Parsed {
                        request,
                        buffer,
                        tree,
                    });
                }
                Effect::Complete {
                    request,
                    source,
                    input,
                } => self.scripts.complete(request, source, input),
                Effect::CompleteWord {
                    request,
                    word,
                    mode,
                } => {
                    self.scripts.complete_word(request, word, mode);
                }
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
                // No server runs here, and one that cannot list symbols says so.
                Effect::Document(job) => match *job {
                    DocumentJob::Ask {
                        request,
                        query: Query::Symbols,
                        ..
                    } => self.send(Event::ServerAnswered {
                        request,
                        answer: Answer::Failed("no language server is running".to_owned()),
                    }),
                    // With no server here, what waits on them goes on at once.
                    DocumentJob::FilesWillChange {
                        session,
                        command,
                        data,
                        ..
                    } => {
                        let said = ["asked".to_owned(), String::new()];
                        self.send(Event::TaskFinished {
                            session,
                            command,
                            name: "language servers".to_owned(),
                            result: Ok(said.into_iter().chain(data).collect()),
                        });
                    }
                    other => self.asked.push(Effect::Document(Box::new(other))),
                },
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
        let mut reading = false;
        loop {
            if [A, B].into_iter().any(|session| self.waiting(session)) {
                let report = self.reports.recv_timeout(LIMIT).expect("a script answers");
                self.send(report);
            } else if self.scripts.tasks_busy("vc status") {
                // The status of a repository is read on a task: wait for what it reads.
                reading = true;
                if let Ok(report) = self.reports.recv_timeout(Duration::from_millis(20)) {
                    self.send(report);
                }
            } else if reading {
                reading = false;
                while let Ok(report) = self.reports.try_recv() {
                    self.send(report);
                }
            } else {
                break;
            }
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

    /// Opens a file, and runs the hooks that opening it owes.
    pub fn open(&mut self, session: SessionId, path: &str, contents: &str) {
        self.open_with(session, path, contents, None);
    }

    /// As `open`, and the read also finds the text an earlier run kept, if given.
    /// What the editor says and asks on the way is not kept.
    pub fn open_with(
        &mut self,
        session: SessionId,
        path: &str,
        contents: &str,
        kept: Option<&str>,
    ) {
        let (asked, said) = (self.asked.len(), self.said.len());
        self.send(Event::OpenFile {
            session,
            path: path.into(),
        });
        // A file already open is only shown.
        if let Some(request) = read_asked(&self.asked[asked..]) {
            self.send(loaded(request, path, contents, kept));
        }
        self.asked.truncate(asked);
        self.said.truncate(said);
        self.settle();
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

/// Waits until `done` holds, looking again after each report. What it looks at, such
/// as a file or Git's index, may change with no report after it: a wait for a report
/// that times out looks once more before it fails.
#[track_caller]
pub fn until(s: &mut Server, done: impl Fn(&Server) -> bool) {
    s.settle();
    while !done(s) {
        match s.reports.recv_timeout(LIMIT) {
            Ok(report) => s.send(report),
            Err(_) => {
                s.settle();
                assert!(done(s), "a script answers: Timeout");
                return;
            }
        }
        s.settle();
    }
}

pub fn said(s: &mut Server, wanted: &str) {
    let heard = s.heard();
    assert!(heard.iter().any(|line| line.contains(wanted)), "{heard:?}");
}

/// The request to read a file among what the editor asks, if it is there.
pub fn read_asked(effects: &[Effect]) -> Option<RequestId> {
    effects.iter().find_map(|effect| match effect {
        Effect::ReadFile { request, .. } => Some(*request),
        _ => None,
    })
}

/// A file read, with these contents, and the text an earlier run kept, if any.
pub fn loaded(request: RequestId, path: &str, contents: &str, kept: Option<&str>) -> Event {
    let (text, format) = decode(contents.as_bytes()).unwrap();
    let result = Ok(Loaded {
        new_format: Default::default(),
        settings: Default::default(),
        path: path.into(),
        recovery: kept.map(|kept| decode(kept.as_bytes()).unwrap().0),
        file: Some(LoadedFile {
            text,
            format,
            stamp: FileStamp::of(contents.as_bytes()),
        }),
    });
    Event::FileRead { request, result }
}

/// Opens a file in an editor that has no scripts to run.
pub fn open_alone(editor: &mut Editor, session: SessionId, path: &str, contents: &str) {
    let effects = editor.handle(Event::OpenFile {
        session,
        path: path.into(),
    });
    if let Some(request) = read_asked(&effects) {
        editor.handle(loaded(request, path, contents, None));
    }
}

/// Opens a file for A as a server would, so that what the core asks for on the way,
/// such as hooks, is carried out.
pub fn visit(s: &mut Server, path: &str, contents: &str) {
    s.asked.clear();
    s.send(Event::OpenFile {
        session: A,
        path: path.into(),
    });
    // A file already open is only shown.
    if let Some(request) = read_asked(&s.asked) {
        s.send(loaded(request, path, contents, None));
    }
}

/// Waits for a prompt's source, and returns what it offers.
pub fn found(s: &mut Server) -> Vec<String> {
    let loading = |s: &Server| {
        let prompt = s.editor.session(A).unwrap().prompt();
        prompt.expect("a prompt is open").is_loading()
    };
    while loading(s) {
        let report = s.reports.recv_timeout(LIMIT).expect("the source answers");
        s.send(report);
        s.settle();
    }
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    let candidates = prompt.candidates_from(0);
    candidates
        .map(|candidate| format!("{} {}", candidate.text, candidate.note))
        .collect()
}

/// Answers a command's request to read a file with these contents.
pub fn loaded_file(s: &mut Server, path: &str) {
    let request = read_asked(&s.asked).expect("a file is asked for");
    s.asked.clear();
    s.send(loaded(request, path, "", None));
    s.settle();
}

/// Notes keep one folder for the whole process, its index and its watcher: tests that set
/// `notes-directory` take turns, or each would take the folder from the others.
pub fn one_notes_folder() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
