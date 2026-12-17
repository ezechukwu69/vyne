//! Vyne's Scheme: an engine with the helpers and the prelude, on its own thread,
//! running the commands the core asks for.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use steel::rvals::{IntoSteelVal, SteelVal};
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use steel_parser::parser::Parser;
use vyne_core::{
    Answered, Binding, BufferMatch, Definition, Event, Forward, Hint, INPUT_MODES, Key, LOCKS,
    LanguageServer, LocalChange, LocalKey, Lock, LockChange, Mode, ModeChange, ModeKind, Placement,
    RequestId, Rule, RuleChange, Runs, SEGMENTS, SERVER_FEATURES, ScriptCall, Segment,
    SegmentChange, SegmentLine, ServerSetting, Setting, Size, StyleChange, Ticket,
};

use crate::context::Context;
use crate::documentation::Documentation;
use crate::helpers;
use crate::host::{JobError, JobId, ScriptThread};
use crate::loading;
use crate::packages::{self, Packages};
use crate::redefine;
use crate::sources::{self, Code, Source};
use crate::style;
use crate::tasks::{self, Tasks};

/// What every engine loads, in order: what Scheme defines things with, then Vyne's
/// own themes and settings, then its commands and keys.
const SOURCES: [(&str, &str); 46] = [
    ("prelude.scm", include_str!("prelude.scm")),
    ("tasks.scm", include_str!("tasks.scm")),
    ("theme.scm", include_str!("theme.scm")),
    ("themes.scm", include_str!("themes.scm")),
    ("commands.scm", include_str!("commands.scm")),
    ("cursors.scm", include_str!("cursors.scm")),
    ("interactive.scm", include_str!("interactive.scm")),
    ("menus.scm", include_str!("menus.scm")),
    ("ui.scm", include_str!("ui.scm")),
    ("help.scm", include_str!("help.scm")),
    ("dired.scm", include_str!("dired.scm")),
    ("remote.scm", include_str!("remote.scm")),
    ("zed.scm", include_str!("zed.scm")),
    ("syntax.scm", include_str!("syntax.scm")),
    ("projects.scm", include_str!("projects.scm")),
    ("bookmarks.scm", include_str!("bookmarks.scm")),
    ("status.scm", include_str!("status.scm")),
    ("packages.scm", include_str!("packages.scm")),
    ("explorer.scm", include_str!("explorer.scm")),
    ("start.scm", include_str!("start.scm")),
    ("replace.scm", include_str!("replace.scm")),
    ("monitor.scm", include_str!("monitor.scm")),
    ("agent.scm", include_str!("agent.scm")),
    ("board.scm", include_str!("board.scm")),
    ("browser.scm", include_str!("browser.scm")),
    ("rex.scm", include_str!("rex.scm")),
    ("workspaces.scm", include_str!("workspaces.scm")),
    ("language.scm", include_str!("language.scm")),
    ("catalogue.scm", include_str!("catalogue.scm")),
    ("compile.scm", include_str!("compile.scm")),
    ("formatting.scm", include_str!("formatting.scm")),
    ("spelling.scm", include_str!("spelling.scm")),
    ("notes.scm", include_str!("notes.scm")),
    ("local-history.scm", include_str!("local-history.scm")),
    ("agenda.scm", include_str!("agenda.scm")),
    ("http-client.scm", include_str!("http-client.scm")),
    ("rectangles.scm", include_str!("rectangles.scm")),
    ("registers.scm", include_str!("registers.scm")),
    ("lines.scm", include_str!("lines.scm")),
    ("undo.scm", include_str!("undo.scm")),
    ("outside.scm", include_str!("outside.scm")),
    ("git.scm", include_str!("git.scm")),
    ("debug.scm", include_str!("debug.scm")),
    ("testing.scm", include_str!("testing.scm")),
    ("health.scm", include_str!("health.scm")),
    ("internal.scm", include_str!("internal.scm")),
];

/// What the Scheme code has declared. Only plain data: Rust keeps no Scheme values.
#[derive(Default)]
pub(crate) struct Declared {
    /// Changes to themes and settings the core has not been told of.
    pub(crate) styles: Vec<StyleChange>,
    /// While a file is evaluated, the setting values refused, which do not stop it.
    pub(crate) refused: Option<Vec<String>>,
    /// The number of the last form of a user's file that was begun.
    pub(crate) reached: Option<usize>,
    /// The names of the themes there are.
    pub(crate) themes: BTreeSet<String>,
    /// The faces given a look in every theme.
    pub(crate) faces: BTreeSet<String>,
    /// The settings there are, with their values.
    pub(crate) settings: BTreeMap<String, Setting>,
    /// The settings that hold one of a few words, and are read back as symbols: those
    /// defined with one.
    pub(crate) words: BTreeSet<String>,
    /// Commands the core has not been told of.
    pub(crate) commands: Vec<Definition>,
    /// Keys the core has not been told of.
    pub(crate) bindings: Vec<Binding>,
    /// What about modes the core has not been told of.
    modes: Vec<ModeChange>,
    /// Language servers the core has not been told of.
    languages: Vec<LanguageServer>,
    forwards: Vec<(String, Forward)>,
    server_settings: Vec<(String, ServerSetting)>,
    /// Groups of alternative servers the core has not been told of.
    server_groups: Vec<(String, Vec<String>)>,
    /// What about display rules the core has not been told of.
    rules: Vec<RuleChange>,
    /// What about the status line the core has not been told of.
    segments: Vec<SegmentChange>,
    /// The names of the segments of the status line there are.
    segment_names: BTreeSet<String>,
    /// What about font lock the core has not been told of.
    locks: Vec<LockChange>,
    /// The commands said to read the clipboard that the core has not been told of.
    pub(crate) pasting: Vec<String>,
    /// Whether a source of completions has been defined since it was last told.
    pub(crate) completes: bool,
    /// What about settings in some buffers the core has not been told of.
    pub(crate) locals: Vec<LocalChange>,
    /// The rules of settings in some buffers there are.
    pub(crate) local_keys: BTreeSet<LocalKey>,
    /// The names of the rules of font lock there are.
    lock_names: BTreeSet<String>,
    /// The names of the matching styles scripts have defined.
    pub(crate) matching_styles: BTreeSet<String>,
    /// The names of the faces some theme or declaration gives a look.
    pub(crate) face_names: BTreeSet<String>,
    /// Every function documented from Scheme, by name.
    functions: BTreeMap<String, Documentation>,
    /// The names Vyne's Scheme and the user's code have defined, which defining again
    /// assigns to.
    defined: HashSet<String>,
    /// Where the Scheme definitions are, by name, the latest of a name only.
    pub(crate) sources: BTreeMap<String, Source>,
    /// Lines to show at the cursor that the core has not been told of.
    hints: Vec<Hint>,
    /// Where the packages are, if this server keeps any.
    pub(crate) packages: Option<Packages>,
    /// Whether the command running has written the lockfile, which is then loaded as
    /// it ends.
    pub(crate) relock: bool,
    /// The packages loaded.
    pub(crate) loaded: BTreeMap<String, loading::Loaded>,
    /// The names each package has defined, which it may define again.
    pub(crate) owned: BTreeMap<String, BTreeSet<String>>,
    /// The commands the core has been told of, by name.
    pub(crate) told_commands: BTreeMap<String, Definition>,
    /// What the core has been told keys run.
    pub(crate) told_keys: BTreeMap<(Option<String>, String), String>,
    /// Commands taken back that the core has not been told of.
    pub(crate) undefined: Vec<String>,
}

pub(crate) type Shared<T> = Arc<Mutex<T>>;

pub(crate) fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing is left half changed by a panic: each change is one insertion.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) type Report = Arc<dyn Fn(Event) + Send + Sync>;

/// The script side of the editor. It reports to the core with events: the commands
/// scripts define and the keys they bind, then the outcome of each call.
pub struct Runtime {
    thread: ScriptThread,
    /// The job of each call not yet reported.
    calls: Shared<BTreeMap<Ticket, Option<JobId>>>,
    declared: Shared<Declared>,
    report: Report,
    tasks: Arc<Tasks>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.tasks.close();
    }
}

impl Runtime {
    /// Starts the thread and waits for its engine to be ready. `report` is called on
    /// that thread, and on those that run tasks, and must only pass events on.
    pub fn spawn(report: impl Fn(Event) + Send + Sync + 'static) -> io::Result<Self> {
        Self::spawn_with(|_| {}, report)
    }

    /// As [`Runtime::spawn`], with more helpers: `extend` is given each new engine
    /// before any Scheme is loaded.
    pub fn spawn_with(
        extend: impl FnMut(&mut Engine) + Send + 'static,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::spawn_with_packages(None, extend, report)
    }

    /// As [`Runtime::spawn_with`], for a server that keeps packages. Those that come
    /// with Vyne are loaded with it, unless the lockfile or safe start leaves them
    /// out; the others are for [`Runtime::evaluate_package`].
    pub fn spawn_with_packages(
        packages: Option<Packages>,
        mut extend: impl FnMut(&mut Engine) + Send + 'static,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let declared = Shared::<Declared>::default();
        let theirs = Arc::clone(&declared);
        let report: Report = Arc::new(report);
        let tasks = Tasks::new(Arc::clone(&report));
        let their_tasks = Arc::clone(&tasks);
        let thread = ScriptThread::spawn(move || {
            // An engine that replaces another has none of its tasks' procedures.
            their_tasks.abandon("the script runtime was restarted");
            engine(&theirs, &their_tasks, packages.as_ref(), &mut extend)
        })?;
        let mut runtime = Self {
            thread,
            calls: Shared::default(),
            declared,
            report,
            tasks,
        };
        // This also tells the core of the built-in commands and keys.
        let (ready, started) = mpsc::channel();
        runtime.evaluate(String::new(), move |result| {
            let _ = ready.send(result);
        });
        match started.recv() {
            Ok(Ok(())) => Ok(runtime),
            Ok(Err(error)) => Err(io::Error::other(error)),
            Err(error) => Err(io::Error::other(error)),
        }
    }

    /// Runs a command, for [`Effect::RunScript`](vyne_core::Effect). Its
    /// [`Event::ScriptDone`] follows.
    pub fn run(&mut self, call: ScriptCall) {
        let ticket = call.ticket;
        let command = call.command.clone();
        let calls = Arc::clone(&self.calls);
        let (declared, report) = (Arc::clone(&self.declared), Arc::clone(&self.report));
        lock(&self.calls).insert(ticket, None);
        let theirs = Arc::clone(&self.declared);
        let job = self.thread.submit(
            move |engine| call_command(engine, &theirs, call),
            move |answer| {
                lock(&calls).remove(&ticket);
                let result = match answer {
                    Ok(result) => result,
                    Err(JobError::Interrupted) => Err("interrupted".to_owned()),
                    Err(JobError::Panicked) => {
                        report(Event::ScriptRestarted);
                        Err("the script runtime failed and was restarted".to_owned())
                    }
                    Err(JobError::Stopped) => Err("the script runtime has stopped".to_owned()),
                };
                send_definitions(&declared, &report);
                report(Event::ScriptDone {
                    ticket,
                    result: result.map_err(|error| format!("{command}: {error}")),
                });
            },
        );
        // Unless it has been reported already.
        if let Some(waiting) = lock(&self.calls).get_mut(&ticket) {
            *waiting = Some(job);
        }
    }

    /// Runs a call's hooks on a thread that runs tasks, for
    /// [`Effect::RunBeside`](vyne_core::Effect). Their [`Event::ScriptDone`] follows,
    /// from that thread.
    pub fn run_beside(&mut self, call: ScriptCall) {
        let (ticket, hook) = (call.ticket, call.command.clone());
        let context = Context::new(call);
        let id = self.tasks.new_hook(ticket, context.clone());
        let tasks = Arc::clone(&self.tasks);
        // Only the script thread changes the tables of tasks.
        self.thread.submit(
            move |engine| {
                let argument = context.into_steelval()?;
                let given = vec![isize::try_from(id).unwrap_or(isize::MAX).into_steelval()?];
                let given = [given, vec![hook.into_steelval()?, argument]].concat();
                engine.call_function_by_name_with_args("%hook-beside!", given)
            },
            move |answer| match answer {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => tasks.failed(id, error.to_string()),
                Err(error) => tasks.failed(id, format!("{error:?}")),
            },
        );
    }

    /// Whether a hook run beside typing, or a font lock rule's procedure, is still to
    /// end, and so may yet be overdue.
    pub fn hooks_running(&self) -> bool {
        self.tasks.hooks_running()
    }

    /// Whether a task named from `prefix` is waiting or running, or one's end is being
    /// reported: for a leaving client to wait on a formatter, and for tests to wait on
    /// what a task reads.
    #[doc(hidden)]
    pub fn tasks_busy(&self, prefix: &str) -> bool {
        self.tasks.busy(prefix)
    }

    /// Stops the hooks run beside typing, and the font lock rules' procedures, that
    /// have taken longer than a limit, and reports them as failed.
    pub fn stop_overdue(&mut self, limit: Duration) {
        for worker in self.tasks.overrun(limit) {
            self.thread.submit(
                move |engine| {
                    let worker = isize::try_from(worker).unwrap_or(isize::MAX);
                    let given = vec![worker.into_steelval()?];
                    engine.call_function_by_name_with_args("%task-stop!", given)
                },
                |_| {},
            );
        }
    }

    /// Stops a call, for [`Effect::InterruptScript`](vyne_core::Effect).
    pub fn interrupt(&mut self, ticket: Ticket) {
        let job = lock(&self.calls).get(&ticket).copied().flatten();
        if let Some(job) = job {
            self.thread.interrupt(job);
        }
    }

    /// Asks a source for the candidates of an input, for
    /// [`Effect::Complete`](vyne_core::Effect). Their [`Event::Completed`] follows,
    /// from the thread that finds them.
    pub fn complete(&mut self, request: RequestId, source: u64, input: String) {
        let report = Arc::clone(&self.report);
        self.thread.submit(
            move |engine| {
                let given = vec![number(request.0), number(source), input.into()];
                let asked = engine.call_function_by_name_with_args("%source-ask!", given);
                asked.map(|_| ()).map_err(|error| error.to_string())
            },
            move |answer| {
                // Asking failed, so no task will say anything.
                let error = match answer {
                    Ok(Ok(())) => return,
                    Ok(Err(error)) => error,
                    Err(error) => format!("{error:?}"),
                };
                let result = Err(error);
                report(Event::Completed { request, result });
            },
        );
    }

    /// Asks the completion sources of scripts about a word, for
    /// [`Effect::CompleteWord`](vyne_core::Effect). Their [`Event::Completed`]
    /// follows, from a thread that runs tasks.
    pub fn complete_word(&mut self, request: RequestId, word: String, mode: String) {
        let report = Arc::clone(&self.report);
        self.thread.submit(
            move |engine| {
                let given = vec![number(request.0), word.into(), mode.into()];
                let asked = engine.call_function_by_name_with_args("%completion-ask!", given);
                asked.map(|_| ()).map_err(|error| error.to_string())
            },
            move |answer| {
                // Asking failed, so no task will say anything.
                let error = match answer {
                    Ok(Ok(())) => return,
                    Ok(Err(error)) => error,
                    Err(error) => format!("{error:?}"),
                };
                let result = Err(error);
                report(Event::Completed { request, result });
            },
        );
    }

    /// Asks the procedure of a font lock rule about some lines, for
    /// [`Effect::MatchLines`](vyne_core::Effect). [`Event::Matched`] follows, from a
    /// thread that runs tasks.
    pub fn match_lines(&mut self, request: RequestId, name: String, lines: Vec<String>) {
        self.match_beside(request, "%lock-match!", move || {
            Ok(vec![name.into_steelval()?, lines.into_steelval()?])
        });
    }

    /// Asks a matching style which texts a query matches, for
    /// [`Effect::MatchStyle`](vyne_core::Effect). [`Event::Matched`] follows, as from
    /// [`Runtime::match_lines`].
    pub fn match_style(
        &mut self,
        request: RequestId,
        name: String,
        query: String,
        candidates: Vec<String>,
    ) {
        self.match_beside(request, "%style-match!", move || {
            let name = name.into_steelval()?;
            let query = query.into_steelval()?;
            Ok(vec![name, query, candidates.into_steelval()?])
        });
    }

    /// Starts a task, with a time limit, by calling a function of Scheme with the
    /// task's number and then the arguments.
    fn match_beside(
        &mut self,
        request: RequestId,
        function: &'static str,
        arguments: impl FnOnce() -> Result<Vec<SteelVal>, steel::SteelErr> + Send + 'static,
    ) {
        // Added here, so that [`Runtime::hooks_running`] counts it from now on.
        let id = self.tasks.new_matching(request);
        let tasks = Arc::clone(&self.tasks);
        self.thread.submit(
            move |engine| {
                let number = isize::try_from(id).unwrap_or(isize::MAX).into_steelval()?;
                let mut given = vec![number];
                given.extend(arguments()?);
                engine.call_function_by_name_with_args(function, given)
            },
            move |answer| match answer {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => tasks.failed(id, error.to_string()),
                Err(error) => tasks.failed(id, format!("{error:?}")),
            },
        );
    }

    /// Forgets a source whose prompt has closed, and stops what it was asked, for
    /// [`Effect::EndSource`](vyne_core::Effect).
    pub fn end_source(&mut self, source: u64, pending: Option<RequestId>) {
        self.thread.submit(
            move |engine| {
                let pending = pending.map_or(0, |request| request.0);
                let given = vec![number(source), number(pending)];
                let ended = engine.call_function_by_name_with_args("%source-end!", given);
                ended.map(|_| ()).map_err(|error| error.to_string())
            },
            |answer| {
                if let Ok(Err(error)) = answer {
                    eprintln!("vyne: a prompt's source was not ended: {error}");
                }
            },
        );
    }

    /// Has the scripts recall each command's answers, the latest first: those given
    /// since the server started and those an earlier run kept.
    pub fn restore_answers(&mut self, answers: Answered) {
        self.restore("%restore-answers!", answers);
    }

    /// Has the scripts give menus the defaults an earlier run kept.
    pub fn restore_defaults(&mut self, defaults: Answered) {
        self.restore("%restore-menu-defaults!", defaults);
    }

    /// Gives a procedure of Vyne's lists, each as its name followed by its items.
    fn restore(&mut self, procedure: &'static str, lists: Answered) {
        self.thread.submit(
            move |engine| {
                let kept: Vec<Vec<String>> = lists
                    .into_iter()
                    .map(|(name, items)| std::iter::once(name).chain(items).collect())
                    .collect();
                let given = vec![kept.into_steelval().map_err(|error| error.to_string())?];
                let done = engine.call_function_by_name_with_args(procedure, given);
                done.map(|_| ()).map_err(|error| error.to_string())
            },
            move |answer| {
                if let Ok(Err(error)) = answer {
                    eprintln!("vyne: {procedure} failed: {error}");
                }
            },
        );
    }

    /// Evaluates code in the engine, after the calls already asked for.
    pub fn evaluate(
        &mut self,
        code: String,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) -> JobId {
        self.evaluate_from(None, None, code, done)
    }

    /// As [`Runtime::evaluate`], for code that is the file at `path`, which help can
    /// then open where something is defined. A value a setting does not take is left
    /// out and the file read on; the result is then an error that says so.
    pub fn evaluate_file(
        &mut self,
        path: &Path,
        code: String,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) -> JobId {
        let path = path.to_str().map(str::to_owned);
        self.evaluate_from(path, None, code, done)
    }

    /// As [`Runtime::evaluate_file`], for the file a package loads, which is refused
    /// whole if it defines a name that is not the package's own.
    pub fn evaluate_package(
        &mut self,
        name: &str,
        path: &Path,
        code: String,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) -> JobId {
        let path = path.to_str().map(str::to_owned);
        self.evaluate_from(path, Some(name.to_owned()), code, done)
    }

    fn evaluate_from(
        &mut self,
        path: Option<String>,
        package: Option<String>,
        code: String,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) -> JobId {
        let (declared, report) = (Arc::clone(&self.declared), Arc::clone(&self.report));
        let theirs = Arc::clone(&self.declared);
        self.thread.submit(
            move |engine| {
                if let Some(name) = package {
                    let source = loading::Source {
                        name,
                        entry: path.map(PathBuf::from),
                        bundled: None,
                        code,
                        requires: Vec::new(),
                    };
                    return loading::load(engine, &theirs, source);
                }
                let Some(path) = path else {
                    let result = run_code(engine, &theirs, code, None);
                    return result.map(drop).map_err(|error| error.to_string());
                };
                lock(&theirs).refused = Some(Vec::new());
                let mut problems = run_file(engine, &theirs, &code, &path);
                problems.extend(lock(&theirs).refused.take().unwrap_or_default());
                match problems.is_empty() {
                    true => Ok(()),
                    false => Err(problems.join("; ")),
                }
            },
            move |answer| {
                send_definitions(&declared, &report);
                done(answer.unwrap_or_else(|error| Err(format!("{error:?}"))));
            },
        )
    }

    /// Stops code given to [`Runtime::evaluate`], whose callback then hears of it.
    pub fn stop(&self, job: JobId) {
        self.thread.interrupt(job);
    }

    /// Every function Scheme has been given or has declared, by name.
    pub fn documentation(&self) -> Vec<Documentation> {
        let mut functions: BTreeMap<String, Documentation> = helpers::documentation()
            .into_iter()
            .map(|function| (function.name.clone(), function))
            .collect();
        functions.extend(lock(&self.declared).functions.clone());
        functions.into_values().collect()
    }
}

/// A number as Scheme counts. Those of requests and sources stay small.
fn number(number: u64) -> SteelVal {
    SteelVal::IntV(isize::try_from(number).unwrap_or(isize::MAX))
}

/// Tells the core of what was declared since it was last told: commands, keys, and
/// changes to themes and settings.
fn send_definitions(declared: &Mutex<Declared>, report: &Report) {
    let completes = std::mem::take(&mut lock(declared).completes);
    if completes {
        report(Event::DeclareCompletionSources);
    }
    let (servers, forwards, settings, groups) = {
        let mut declared = lock(declared);
        let servers = std::mem::take(&mut declared.languages);
        let forwards = std::mem::take(&mut declared.forwards);
        (
            servers,
            forwards,
            std::mem::take(&mut declared.server_settings),
            std::mem::take(&mut declared.server_groups),
        )
    };
    if !(servers.is_empty() && forwards.is_empty() && settings.is_empty() && groups.is_empty()) {
        report(Event::DeclareLanguageServers {
            servers,
            forwards,
            settings,
            groups,
        });
    }
    let (definitions, modes, hints, bindings, changes, rules, locks, locals, pasting, segments) = {
        let mut declared = lock(declared);
        let declared = &mut *declared;
        // Kept, for what a package replaces to be put back.
        for command in &declared.commands {
            let told = &mut declared.told_commands;
            told.insert(command.name.clone(), command.clone());
        }
        for binding in &declared.bindings {
            let at = loading::place(binding);
            declared.told_keys.insert(at, binding.command.clone());
        }
        (
            std::mem::take(&mut declared.commands),
            std::mem::take(&mut declared.modes),
            std::mem::take(&mut declared.hints),
            std::mem::take(&mut declared.bindings),
            std::mem::take(&mut declared.styles),
            std::mem::take(&mut declared.rules),
            std::mem::take(&mut declared.locks),
            std::mem::take(&mut declared.locals),
            std::mem::take(&mut declared.pasting),
            std::mem::take(&mut declared.segments),
        )
    };
    if !changes.is_empty() {
        report(Event::Restyle { changes });
    }
    let names = std::mem::take(&mut lock(declared).undefined);
    if !names.is_empty() {
        report(Event::Undefine { names });
    }
    if !definitions.is_empty() {
        report(Event::Define { definitions });
    }
    if !modes.is_empty() {
        report(Event::DeclareModes { changes: modes });
    }
    if !segments.is_empty() {
        report(Event::DeclareSegments { changes: segments });
    }
    if !rules.is_empty() {
        report(Event::DeclareRules { changes: rules });
    }
    if !locks.is_empty() {
        report(Event::DeclareLocks { changes: locks });
    }
    if !pasting.is_empty() {
        report(Event::DeclarePasting { commands: pasting });
    }
    if !locals.is_empty() {
        report(Event::DeclareLocals { changes: locals });
    }
    if !hints.is_empty() {
        report(Event::DeclareHints { hints });
    }
    if !bindings.is_empty() {
        report(Event::Bind { bindings });
    }
}

/// A new engine. Whatever an earlier one declared and had not reported went with it.
fn engine(
    declared: &Shared<Declared>,
    tasks: &Arc<Tasks>,
    packages: Option<&Packages>,
    extend: &mut dyn FnMut(&mut Engine),
) -> Engine {
    *lock(declared) = Declared {
        packages: packages.cloned(),
        ..Declared::default()
    };
    let mut engine = Engine::new();
    helpers::register(&mut engine);
    let helpers = helpers::documentation();
    lock(declared)
        .hints
        .extend(helpers.iter().filter_map(hint_of));
    style::register(&mut engine, declared);

    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%document!",
        move |name: String,
              category: String,
              arguments: String,
              description: String,
              example: String| {
            document(
                &mut lock(&theirs),
                Documentation {
                    name,
                    category,
                    arguments,
                    description,
                    example,
                },
            )
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-command!",
        move |name: String, category: String, description: String, example: String| {
            declare(
                &mut lock(&theirs),
                Definition {
                    // Keys of a prompt are no use picked from a list.
                    interactive: category != "prompts",
                    name,
                    description,
                    category,
                    example,
                    runs: Runs::Script,
                },
            )
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-helper-command!",
        move |name: String,
              helper: String,
              category: String,
              description: String,
              example: String,
              interactive: bool| {
            declare(
                &mut lock(&theirs),
                Definition {
                    name,
                    description,
                    category,
                    example,
                    interactive,
                    runs: Runs::Helper(helper),
                },
            )
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%bind-key!", move |keys: String, command: String| {
        Key::sequence(&keys).map_err(|error| error.to_string())?;
        lock(&theirs).bindings.push(Binding {
            keymap: None,
            keys,
            command,
        });
        Ok::<(), String>(())
    });
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%bind-key-in!",
        move |keymap: String, keys: String, command: String| {
            Key::sequence(&keys).map_err(|error| error.to_string())?;
            lock(&theirs).bindings.push(Binding {
                keymap: Some(keymap),
                keys,
                command,
            });
            Ok::<(), String>(())
        },
    );

    register_pasting(&mut engine, declared);
    register_modes(&mut engine, declared);
    register_help(&mut engine, declared);
    register_display(&mut engine, declared);
    register_locks(&mut engine, declared);
    register_languages(&mut engine, declared);
    tasks::register(&mut engine, tasks);
    crate::directories::register(&mut engine);
    crate::cargo::register(&mut engine);
    crate::vcs::register(&mut engine);
    crate::vcjj::register(&mut engine);
    crate::vclog::register(&mut engine);
    crate::vcbranch::register(&mut engine);
    crate::vcremote::register(&mut engine);
    crate::vcblame::register(&mut engine);
    crate::vcaskpass::register(&mut engine);
    crate::vcbisect::register(&mut engine);
    crate::vcmerge::register(&mut engine);
    crate::vcsplit::register(&mut engine);
    crate::vcstash::register(&mut engine);
    crate::vctodo::register(&mut engine);
    crate::remote_directories::register(&mut engine);
    crate::http::register(&mut engine);
    crate::http_client::register(&mut engine);
    crate::forge::register(&mut engine);
    crate::review_agent::register(&mut engine);
    crate::topics::register(&mut engine);
    crate::suggest::register(&mut engine);
    crate::projects::register(&mut engine);
    crate::tags::register(&mut engine);
    crate::spell::register(&mut engine);
    crate::notes::register(&mut engine);
    crate::agenda::register(&mut engine);
    crate::outside::register(&mut engine);
    crate::tools::register(&mut engine);
    crate::syntax::register(&mut engine);
    crate::health::register(&mut engine);
    crate::packages::register(&mut engine, packages.cloned(), declared);

    extend(&mut engine);
    for (file, source) in SOURCES {
        let found = sources::definitions(source, Code::Vyne(file));
        lock(declared).sources.extend(found);
        let none = HashSet::new();
        let names = redefine::Names {
            defined: &none,
            fixed: &none,
        };
        let prepared = redefine::prepare(source.to_owned(), &names);
        engine.run(prepared.code).expect("Vyne's own Scheme loads");
        lock(declared).defined.extend(prepared.names);
    }
    // Before commands are given values, so that theirs have them too.
    for (name, _, file, code) in packages::bundled_to_load(packages) {
        let source = loading::Source {
            name: name.to_owned(),
            entry: None,
            bundled: Some(file),
            code: code.to_owned(),
            requires: Vec::new(),
        };
        if let Err(error) = loading::load(&mut engine, declared, source) {
            eprintln!("vyne: the package {name} that comes with Vyne failed: {error}");
        }
    }
    // What is declared from here on is the user's (see %origin in prelude.scm).
    engine
        .run("(set! %origin \"yours\")")
        .expect("Vyne's own Scheme loads");
    name_commands(&mut engine, declared);
    engine
}

/// Refuses a package's file if it defines a name that is not the package's own, and
/// returns the names it defines.
pub(crate) fn check_package(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    package: &str,
    code: &str,
) -> Result<Vec<String>, String> {
    let none = HashSet::new();
    let names = redefine::Names {
        defined: &none,
        fixed: &none,
    };
    let found = redefine::prepare(code.to_owned(), &names).names;
    let (defined, owned) = {
        let declared = lock(declared);
        let owned = declared.owned.get(package).cloned().unwrap_or_default();
        (declared.defined.clone(), owned)
    };
    packages::check_names(package, &found, |name| {
        !owned.contains(name) && (defined.contains(name) || engine.extract_value(name).is_ok())
    })?;
    Ok(found)
}

/// The size a display rule asks for: nothing, a percent, or `lines`, `columns` or
/// both, each followed by its number.
fn rule_size(written: &str) -> Result<Option<Size>, String> {
    let words: Vec<&str> = written.split_whitespace().collect();
    let size = match words[..] {
        [] => return Ok(None),
        [percent] => percent
            .parse()
            .ok()
            .filter(|percent| (1..=99).contains(percent))
            .map(Size::Percent),
        _ => cells(&words),
    };
    size.map(Some).ok_or_else(|| {
        format!(
            "a size is a percent from 1 to 99, or (list 'lines n), (list 'columns n) or both, not {written}"
        )
    })
}

/// The lines and columns written as words and numbers, each measure once at most.
fn cells(words: &[&str]) -> Option<Size> {
    let (mut lines, mut columns) = (None, None);
    for pair in words.chunks(2) {
        let [unit, number] = pair else {
            return None;
        };
        let number = number.parse().ok().filter(|n| (1..=10_000).contains(n))?;
        let measure = match *unit {
            "lines" => &mut lines,
            "columns" => &mut columns,
            _ => return None,
        };
        if measure.replace(number).is_some() {
            return None;
        }
    }
    Some(Size::Cells { lines, columns })
}

/// What begins a place of a display rule that names a workspace.
const WORKSPACE_PLACE: &str = "workspace:";

/// The functions with which Scheme declares where buffers are shown.
fn register_display(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-display-rule!",
        move |name: String,
              kind: String,
              value: String,
              places: Vec<String>,
              size: String,
              focus: bool| {
            if name.trim().is_empty() {
                return Err("a display rule needs a name".to_owned());
            }
            // A place may instead name the workspace the buffer is shown in.
            let (spaces, mut places): (Vec<String>, Vec<String>) = places
                .into_iter()
                .partition(|place| place.starts_with(WORKSPACE_PLACE));
            let workspace = spaces.first().map(|place| &place[WORKSPACE_PLACE.len()..]);
            if spaces.len() > 1 {
                return Err(format!("the rule {name} names more than one workspace"));
            }
            if workspace.is_some_and(|w| w.trim().is_empty() || w.chars().any(char::is_control)) {
                return Err(format!("the rule {name} names no workspace"));
            }
            let workspace = workspace.map(str::to_owned);
            // One that only names a workspace shows the buffer in the window there.
            if workspace.is_some() && places.is_empty() {
                places.push("this-window".to_owned());
            }
            let places: Vec<Placement> = places
                .iter()
                .map(|place| Placement::named(place))
                .collect::<Result<_, _>>()?;
            if places.is_empty() {
                return Err(format!("the rule {name} needs a place to show buffers"));
            }
            let size = rule_size(&size)?;
            let matcher = BufferMatch::written(&kind, &value)?;
            lock(&theirs).rules.push(RuleChange::Declare(Rule {
                name,
                matcher,
                places,
                size,
                focus,
                workspace,
            }));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%remove-display-rule!", move |name: String| {
        lock(&theirs).rules.push(RuleChange::Remove(name));
    });
}

/// The function with which Scheme declares language servers.
fn register_languages(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-language-server!",
        move |name: String,
              command: Vec<String>,
              modes: Vec<Vec<String>>,
              roots: Vec<String>,
              files: String,
              options: String| {
            if name.trim().is_empty() {
                return Err("a language server needs a name".to_owned());
            }
            let modes = modes.into_iter().map(|pair| match pair.as_slice() {
                [mode, language] => Ok((mode.clone(), language.clone())),
                _ => Err(format!(
                    "each mode of {name} is a list of a major mode and a language"
                )),
            });
            let modes = modes.collect::<Result<_, _>>()?;
            let server = LanguageServer::new(name, command, modes, &files, roots, options)?;
            lock(&theirs).languages.push(server);
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-language-server-group!",
        move |name: String, names: Vec<String>| {
            if name.trim().is_empty() || names.iter().any(|one| one.trim().is_empty()) {
                return Err("a group of language servers needs names".to_owned());
            }
            lock(&theirs).server_groups.push((name, names));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%forward-server-requests!",
        move |name: String,
              notification: String,
              partner: String,
              command: String,
              reply: String| {
            let said = [&notification, &partner, &command, &reply];
            if said.iter().any(|one| one.trim().is_empty()) {
                return Err("forwarding needs every name".to_owned());
            }
            let forward = Forward {
                notification,
                partner,
                command,
                reply,
            };
            lock(&theirs).forwards.push((name, forward));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%set-language-server-settings!",
        move |name: String, settings: String| {
            let setting = ServerSetting::Settings(settings);
            lock(&theirs).server_settings.push((name, setting));
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%override-language-server-settings!",
        move |name: String, settings: String| {
            let setting = ServerSetting::Override(settings);
            lock(&theirs).server_settings.push((name, setting));
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%set-language-server-trace!",
        move |name: String, level: String| {
            if !["", "messages", "verbose"].contains(&level.as_str()) {
                return Err(format!("{level} is not messages or verbose"));
            }
            lock(&theirs)
                .server_settings
                .push((name, ServerSetting::Trace(level)));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%disable-language-server-features!",
        move |name: String, features: Vec<String>| {
            let known = |one: &&String| !SERVER_FEATURES.contains(&one.as_str());
            if let Some(unknown) = features.iter().find(known) {
                let known = SERVER_FEATURES.join(", ");
                return Err(format!("{unknown} is none of a server's features: {known}"));
            }
            let setting = ServerSetting::Disabled(features);
            lock(&theirs).server_settings.push((name, setting));
            Ok::<(), String>(())
        },
    );
}

/// The functions with which Scheme declares font lock.
fn register_locks(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%add-font-lock-procedure!",
        move |name: String, kind: String, value: String, face: String| {
            let buffers = BufferMatch::written(&kind, &value)?;
            declare_lock(&theirs, name.clone(), &face.clone(), || {
                Lock::procedure(name, buffers, face)
            })
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%add-font-lock!",
        move |name: String,
              kind: String,
              value: String,
              pattern: String,
              face: String,
              group: isize| {
            let buffers = BufferMatch::written(&kind, &value)?;
            let group =
                usize::try_from(group).map_err(|_| format!("the pattern has no group {group}"))?;
            declare_lock(&theirs, name.clone(), &face.clone(), || {
                Lock::new(name, buffers, &pattern, group, face)
            })
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%remove-font-lock!", move |name: String| {
        let mut declared = lock(&theirs);
        declared.lock_names.remove(&name);
        declared.locks.push(LockChange::Remove(name));
    });
}

/// Declares a rule of font lock, if it has a name and a face that shows, and there is
/// room for it.
fn declare_lock(
    declared: &Mutex<Declared>,
    name: String,
    face: &str,
    rule: impl FnOnce() -> Result<Lock, String>,
) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("a rule of font lock needs a name".to_owned());
    }
    let mut declared = lock(declared);
    if !declared.face_names.contains(face) {
        return Err(format!(
            "there is no face {face}: give it a look with define-face first"
        ));
    }
    if declared.lock_names.len() >= LOCKS && !declared.lock_names.contains(&name) {
        return Err(format!(
            "there are {LOCKS} rules of font lock, which is the most"
        ));
    }
    let rule = rule()?;
    declared.lock_names.insert(name);
    declared.locks.push(LockChange::Add(rule));
    Ok(())
}

/// The function with which Scheme says which commands read the clipboard.
fn register_pasting(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn("%declare-pasting!", move |command: String| {
        lock(&theirs).pasting.push(command);
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%declare-completion-source!", move || {
        lock(&theirs).completes = true;
    });
}

/// The functions with which Scheme declares modes and hooks.
fn register_modes(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-mode!",
        move |name: String, title: String, description: String, major: bool| {
            let parts = [
                ("name", &name),
                ("title", &title),
                ("description", &description),
            ];
            if let Some((part, _)) = parts.iter().find(|(_, text)| text.trim().is_empty()) {
                return Err(format!("{name:?} needs a {part}"));
            }
            // These keymaps have uses of their own.
            if INPUT_MODES.contains(&name.as_str()) {
                return Err(format!("{name:?} is the name of a keymap of Vyne's"));
            }
            let kind = if major {
                ModeKind::Major
            } else {
                ModeKind::Minor
            };
            lock(&theirs).modes.push(ModeChange::Define(Mode {
                name,
                title,
                kind,
                description,
            }));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-input-mode!",
        move |name: String, title: String, description: String| {
            if !INPUT_MODES.contains(&name.as_str()) {
                let those = INPUT_MODES.join(", ");
                return Err(format!(
                    "the input modes are {those}, and {name:?} is none of them"
                ));
            }
            lock(&theirs).modes.push(ModeChange::Define(Mode {
                name,
                title,
                kind: ModeKind::Input,
                description,
            }));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-mode-files!",
        move |pattern: String, mode: String| {
            let change = ModeChange::Files { pattern, mode };
            lock(&theirs).modes.push(change);
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%form-reached!", move |at: usize| {
        lock(&theirs).reached = Some(at);
    });
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-segment!",
        move |name: String, line: String, right: bool, priority: isize| {
            let priority = u8::try_from(priority).ok().filter(|&n| n > 0);
            let priority = priority.ok_or("a segment's priority is a number from 1 to 255")?;
            if name.trim().is_empty() {
                return Err("a segment needs a name".to_owned());
            }
            if name == "tab-label" {
                return Err("tab-label is what define-tab-label! sets".to_owned());
            }
            let line = match line.as_str() {
                "status" => SegmentLine::Status,
                "tab" => SegmentLine::Tab,
                "workspace" => SegmentLine::Workspace,
                _ => return Err(format!("there is no {line} line")),
            };
            let mut declared = lock(&theirs);
            if declared.segment_names.len() >= SEGMENTS && !declared.segment_names.contains(&name) {
                return Err(format!("there are {SEGMENTS} segments, which is the most"));
            }
            declared.segment_names.insert(name.clone());
            declared.segments.push(SegmentChange::Add(Segment {
                name,
                line,
                right,
                priority,
                only: None,
            }));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%segment-only!", move |name: String, style: String| {
        lock(&theirs)
            .segments
            .push(SegmentChange::Only(name, style));
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%remove-segment!", move |name: String| {
        let mut declared = lock(&theirs);
        declared.segment_names.remove(&name);
        declared.segments.push(SegmentChange::Remove(name));
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%declare-hook!", move |hook: String| {
        lock(&theirs).modes.push(ModeChange::Hooked(hook));
    });
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-hint!",
        move |mode: String, name: String, line: String| {
            lock(&theirs).hints.push(Hint { mode, name, line });
        },
    );
    engine.register_fn("%check-keys", |keys: String| {
        Key::sequence(&keys)
            .map(|keys| {
                let written: Vec<String> = keys.iter().map(Key::to_string).collect();
                written.join(" ")
            })
            .map_err(|error| error.to_string())
    });
    engine.register_fn("%typed-command", |name: String| {
        // The keys that run a command by typing its name.
        let letters: Vec<String> = name.chars().map(String::from).collect();
        format!("M-x {} RET", letters.join(" "))
    });
}

/// The functions with which help asks what there is.
fn register_help(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn("function-names", move || {
        let mut names: BTreeSet<String> = helpers::documentation()
            .into_iter()
            .map(|function| function.name)
            .collect();
        names.extend(lock(&theirs).functions.keys().cloned());
        names.into_iter().collect::<Vec<String>>()
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("definition-source", move |name: String| {
        // What Scheme defines of a name replaces what Rust does.
        let defined = lock(&theirs).sources.get(&name).cloned();
        sources::of(&name, defined).map(|(source, run)| {
            let mut text = source.text;
            if let Some(run) = run {
                text += &format!("\n\nIts Rust, in {}:\n\n{}", run.place, run.text);
            }
            vec![source.place, text]
        })
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("definition-place", move |name: String| {
        let defined = lock(&theirs).sources.get(&name).cloned();
        let found = sources::of(&name, defined);
        // The function that does the work, where a command is only declared.
        let at = found.and_then(|(source, run)| run.unwrap_or(source).at);
        at.map(|at| {
            let kind = if at.vyne { "vyne" } else { "file" };
            vec![kind.to_owned(), at.file, at.line.to_string()]
        })
    });
    engine.register_fn("vyne-source", |file: String| {
        let scheme = SOURCES.iter().find(|(name, _)| *name == file);
        let bundled = packages::BUNDLED.iter().find(|one| one.2 == file);
        scheme
            .map(|&(_, text)| text)
            .or_else(|| bundled.map(|one| one.3))
            .or_else(|| sources::rust_file(&file))
            .map(str::to_owned)
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("function-documentation", move |name: String| {
        // What Scheme says of a name replaces what Rust says.
        let found = lock(&theirs).functions.get(&name).cloned().or_else(|| {
            let mut helpers = helpers::documentation().into_iter();
            helpers.find(|function| function.name == name)
        });
        found.map(|function| {
            vec![
                function.category,
                function.arguments,
                function.description,
                function.example,
            ]
        })
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("setting-names", move || {
        let declared = lock(&theirs);
        declared.settings.keys().cloned().collect::<Vec<String>>()
    });
}

/// Gives each of Vyne's own commands as a value under its name, for keys to be bound
/// to, unless Scheme already has something of that name.
pub(crate) fn name_commands(engine: &mut Engine, declared: &Mutex<Declared>) -> Vec<String> {
    let names: Vec<String> = lock(declared)
        .commands
        .iter()
        .map(|command| command.name.clone())
        .collect();
    let named: Vec<&String> = names
        .iter()
        .filter(|name| engine.extract_value(name).is_err())
        .collect();
    let definitions: String = named
        .iter()
        .map(|name| format!("(define {name} (%command \"{name}\"))\n"))
        .collect();
    engine
        .run(definitions)
        .expect("a command's name can name its value");
    let named: Vec<String> = named.into_iter().cloned().collect();
    lock(declared).defined.extend(named.iter().cloned());
    named
}

/// Keeps a command for the core, unless part of its documentation is missing.
fn declare(declared: &mut Declared, command: Definition) -> Result<(), String> {
    let missing = [
        ("name", &command.name),
        ("category", &command.category),
        ("description", &command.description),
        ("example", &command.example),
    ]
    .into_iter()
    .find(|(_, text)| text.trim().is_empty());
    if let Some((part, _)) = missing {
        return Err(format!("{:?} needs a {part}", command.name));
    }
    declared.commands.push(command);
    Ok(())
}

/// The line shown at the cursor while a call of a function is typed in Scheme: how
/// it is called and the first sentence about it. Vyne's own parts have none.
fn hint_of(function: &Documentation) -> Option<Hint> {
    let Documentation {
        name,
        arguments,
        description,
        ..
    } = function;
    if name.starts_with('%') {
        return None;
    }
    let space = if arguments.is_empty() { "" } else { " " };
    let first = match description.split_once(". ") {
        Some((first, _)) => format!("{first}."),
        None => description.clone(),
    };
    Some(Hint {
        mode: "scheme-mode".to_owned(),
        name: name.clone(),
        line: format!("({name}{space}{arguments}): {first}"),
    })
}

fn document(declared: &mut Declared, function: Documentation) -> Result<(), String> {
    if let Some(part) = function.missing() {
        return Err(format!("{:?} needs a {part}", function.name));
    }
    declared.hints.extend(hint_of(&function));
    declared.functions.insert(function.name.clone(), function);
    Ok(())
}

fn call_command(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    mut call: ScriptCall,
) -> Result<vyne_core::ScriptOutcome, String> {
    if let Some(code) = call.code.take() {
        return evaluate_in(engine, declared, call, code);
    }
    // What is called, and what it is given besides the context.
    let (function, given) = match std::mem::take(&mut call.hooks) {
        hooks if hooks.is_empty() => ("%run-command", call.command.clone().into_steelval()),
        // Each as a list of its name and then what it is about.
        hooks => {
            let listed: Vec<Vec<String>> = hooks
                .into_iter()
                .map(|hook| std::iter::once(hook.name).chain(hook.data).collect())
                .collect();
            ("%run-hooks", listed.into_steelval())
        }
    };
    let given = given.map_err(|error| error.to_string())?;
    let context = Context::new(call);
    let argument = context
        .clone()
        .into_steelval()
        .map_err(|error| error.to_string())?;
    let result = engine.call_function_by_name_with_args(function, vec![given, argument.clone()]);
    let relock = std::mem::take(&mut lock(declared).relock);
    // While there is a context for the packages' hooks to act through.
    let problems = match relock && result.is_ok() {
        true => loading::apply(engine, declared, &argument),
        false => Vec::new(),
    };
    // Closed whether the command succeeded or not.
    let outcome = context.close();
    result.map_err(|error| error.to_string())?;
    let mut outcome = outcome?;
    if !problems.is_empty() {
        outcome.messages.push(problems.join("; "));
    }
    Ok(outcome)
}

/// Runs a user's code, in which defining a name again changes what is already there,
/// and returns the value of its last form, unless that was a definition made so.
pub(crate) fn run_code(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    code: String,
    path: Option<&str>,
) -> Result<Option<SteelVal>, steel::SteelErr> {
    let of = path.map_or(Code::Evaluated, Code::User);
    // Steel looks for a relative path in a folder of its own.
    let code = match path {
        Some(path) => sources::required_beside(code, Path::new(path)),
        None => code,
    };
    let found = sources::definitions(&code, of);
    let defined = lock(declared).defined.clone();
    let none = HashSet::new();
    let mut names = redefine::Names {
        defined: &defined,
        fixed: &none,
    };
    let mut prepared = redefine::prepare(code.clone(), &names);
    // Asked of Steel, for the names that had values before the user gave them any.
    let mut fixed = HashSet::new();
    for name in &prepared.names {
        if !defined.contains(name)
            && engine.extract_value(name).is_ok()
            && engine.run(format!("(set! {name} {name})")).is_err()
        {
            fixed.insert(name.clone());
        }
    }
    if !fixed.is_empty() {
        names.fixed = &fixed;
        prepared = redefine::prepare(code, &names);
    }
    let result = engine.run(prepared.code);
    // What was defined before any failure stays.
    let names = prepared.names.into_iter();
    let names: Vec<String> = names
        .filter(|name| engine.extract_value(name).is_ok())
        .collect();
    {
        let mut declared = lock(declared);
        declared.defined.extend(names);
        if result.is_ok() {
            declared.sources.extend(found);
        }
    }
    let value = result?.pop();
    Ok(value.filter(|_| !prepared.assigns_last))
}

/// Runs a user's file. A top-level form that fails is told of with its line, and the
/// other forms are still run. Of a file that cannot be read, the forms before the
/// broken one are run.
fn run_file(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    code: &str,
    path: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    let (code, unread) = match Parser::parse_without_lowering(code) {
        Ok(_) => (code, None),
        Err(error) => {
            // The longest run of whole lines that can be read ends where the broken
            // form begins.
            let mut ends = code.rmatch_indices('\n').map(|(at, _)| at + 1);
            let end = ends.find(|&end| Parser::parse_without_lowering(&code[..end]).is_ok());
            let end = end.unwrap_or(0);
            let skipped = code[end..].lines().enumerate().find(|(_, line)| {
                let line = line.trim();
                !line.is_empty() && !line.starts_with(';')
            });
            let (after, first) = skipped.unwrap_or_default();
            let line = code[..end].matches('\n').count() + after + 1;
            let form = shown(first);
            let unread = format!("line {line}, {form}: {error}; nothing from that line on was run");
            (&code[..end], Some(unread))
        }
    };
    let forms = Parser::parse_without_lowering(code).unwrap_or_default();
    let starts: Vec<usize> = forms
        .iter()
        .map(|form| form.span().start as usize)
        .collect();
    // Each form as it stands, told apart by a call before it on its first line.
    let chunk = |at: usize| {
        let end = starts.get(at + 1).copied().unwrap_or(code.len());
        format!("(%form-reached! {at}) {}", &code[starts[at]..end])
    };
    let mut run = |from: Range<usize>| {
        let mut program = String::new();
        // What stands before the first form is kept, so that lines stay theirs.
        program.push_str(&code[..starts.first().copied().unwrap_or(0)]);
        program.extend(from.map(&chunk));
        lock(declared).reached = None;
        let result = run_code(engine, declared, program, Some(path));
        (result.map(drop), lock(declared).reached)
    };
    let told = |at: usize, error: &steel::SteelErr| {
        let start = starts[at];
        let line = code[..start].matches('\n').count() + 1;
        let form = shown(code[start..].lines().next().unwrap_or_default());
        format!("line {line}, {form}: {error}")
    };
    let mut from = 0;
    while from < starts.len() {
        match run(from..starts.len()) {
            (Ok(()), _) => break,
            (Err(error), Some(at)) => {
                problems.push(told(at, &error));
                from = at + 1;
            }
            // Nothing ran, as a name is unknown somewhere. One at a time, then, and
            // again for those that waited on a later one.
            (Err(_), None) => {
                let mut waiting: Vec<usize> = (from..starts.len()).collect();
                loop {
                    let mut failed = Vec::new();
                    let mut later = Vec::new();
                    for &at in &waiting {
                        match run(at..at + 1) {
                            (Ok(()), _) => {}
                            (Err(error), Some(_)) => problems.push(told(at, &error)),
                            (Err(error), None) => {
                                later.push(at);
                                failed.push(told(at, &error));
                            }
                        }
                    }
                    if later.len() == waiting.len() || later.is_empty() {
                        problems.extend(failed);
                        break;
                    }
                    waiting = later;
                }
                break;
            }
        }
    }
    problems.extend(unread);
    problems
}

/// The start of a line, to say which form is meant.
fn shown(line: &str) -> &str {
    let line = line.trim();
    &line[..line.floor_char_boundary(60)]
}

/// Evaluates code as a call: with `cx` standing for its context, and its last value
/// said.
fn evaluate_in(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    call: ScriptCall,
    code: String,
) -> Result<vyne_core::ScriptOutcome, String> {
    // The whole of a file's buffer has the lines that opening the file shows.
    let whole = code.len() == call.snapshot.text.len() && code == call.snapshot.text.to_string();
    let path = call.path.as_deref().filter(|_| whole);
    let path = path.and_then(Path::to_str).map(str::to_owned);
    let context = Context::new(call);
    let argument = context
        .clone()
        .into_steelval()
        .map_err(|error| error.to_string())?;
    // It stays defined afterwards, but stops working with the call.
    engine.register_value("cx", argument);
    let result = run_code(engine, declared, code, path.as_deref());
    // Closed whether the code succeeded or not.
    let outcome = context.close();
    let value = result.map_err(|error| error.to_string())?;
    let mut outcome = outcome?;
    match value {
        Some(value) if !matches!(value, SteelVal::Void) => {
            outcome.messages.push(format!("{value}"));
        }
        // Something is said, but not over what the code said itself.
        _ if outcome.messages.is_empty() => outcome.messages.push("Evaluated".to_owned()),
        _ => {}
    }
    Ok(outcome)
}
