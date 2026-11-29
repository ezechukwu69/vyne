//! Vyne's Scheme: an engine with the helpers and the prelude, on its own thread,
//! running the commands the core asks for.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};

use steel::rvals::{IntoSteelVal, SteelVal};
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{
    ARGUMENT_KEYS, Binding, BufferMatch, Definition, Event, Hint, Key, MINIBUFFER, Mode,
    ModeChange, ModeKind, Placement, Rule, RuleChange, Runs, SEARCH_KEYS, ScriptCall, Setting,
    StyleChange, Ticket,
};

use crate::context::Context;
use crate::documentation::Documentation;
use crate::helpers;
use crate::host::{JobError, JobId, ScriptThread};
use crate::redefine;
use crate::sources::{self, Source};
use crate::style;
use crate::tasks::{self, Tasks};

/// What every engine loads, in order: what Scheme defines things with, then Vyne's
/// own themes and settings, then its commands and keys.
const SOURCES: [(&str, &str); 8] = [
    ("prelude.scm", include_str!("prelude.scm")),
    ("tasks.scm", include_str!("tasks.scm")),
    ("theme.scm", include_str!("theme.scm")),
    ("commands.scm", include_str!("commands.scm")),
    ("interactive.scm", include_str!("interactive.scm")),
    ("menus.scm", include_str!("menus.scm")),
    ("help.scm", include_str!("help.scm")),
    ("internal.scm", include_str!("internal.scm")),
];

/// What the Scheme code has declared. Only plain data: Rust keeps no Scheme values.
#[derive(Default)]
pub(crate) struct Declared {
    /// Changes to themes and settings the core has not been told of.
    pub(crate) styles: Vec<StyleChange>,
    /// The names of the themes there are.
    pub(crate) themes: BTreeSet<String>,
    /// The settings there are, with their values.
    pub(crate) settings: BTreeMap<String, Setting>,
    /// Commands the core has not been told of.
    commands: Vec<Definition>,
    /// Keys the core has not been told of.
    bindings: Vec<Binding>,
    /// What about modes the core has not been told of.
    modes: Vec<ModeChange>,
    /// What about display rules the core has not been told of.
    rules: Vec<RuleChange>,
    /// Every function documented from Scheme, by name.
    functions: BTreeMap<String, Documentation>,
    /// The names Vyne's Scheme and the user's code have defined, which defining again
    /// assigns to.
    defined: HashSet<String>,
    /// Where the Scheme definitions are, by name, the latest of a name only.
    sources: BTreeMap<String, Source>,
    /// Lines to show at the cursor that the core has not been told of.
    hints: Vec<Hint>,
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
            engine(&theirs, &their_tasks, &mut extend)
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

    /// Stops a call, for [`Effect::InterruptScript`](vyne_core::Effect).
    pub fn interrupt(&mut self, ticket: Ticket) {
        let job = lock(&self.calls).get(&ticket).copied().flatten();
        if let Some(job) = job {
            self.thread.interrupt(job);
        }
    }

    /// Evaluates code in the engine, after the calls already asked for.
    pub fn evaluate(
        &mut self,
        code: String,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) -> JobId {
        let (declared, report) = (Arc::clone(&self.declared), Arc::clone(&self.report));
        let theirs = Arc::clone(&self.declared);
        self.thread.submit(
            move |engine| {
                run_code(engine, &theirs, code)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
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

/// Tells the core of what was declared since it was last told: commands, keys, and
/// changes to themes and settings.
fn send_definitions(declared: &Mutex<Declared>, report: &Report) {
    let (definitions, modes, hints, bindings, changes, rules) = {
        let mut declared = lock(declared);
        (
            std::mem::take(&mut declared.commands),
            std::mem::take(&mut declared.modes),
            std::mem::take(&mut declared.hints),
            std::mem::take(&mut declared.bindings),
            std::mem::take(&mut declared.styles),
            std::mem::take(&mut declared.rules),
        )
    };
    if !changes.is_empty() {
        report(Event::Restyle { changes });
    }
    if !definitions.is_empty() {
        report(Event::Define { definitions });
    }
    if !modes.is_empty() {
        report(Event::DeclareModes { changes: modes });
    }
    if !rules.is_empty() {
        report(Event::DeclareRules { changes: rules });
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
    extend: &mut dyn FnMut(&mut Engine),
) -> Engine {
    *lock(declared) = Declared::default();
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

    register_modes(&mut engine, declared);
    register_help(&mut engine, declared);
    register_display(&mut engine, declared);
    tasks::register(&mut engine, tasks);

    extend(&mut engine);
    for (file, source) in SOURCES {
        let place = format!("Vyne's {file}");
        let found = sources::definitions(source, &place);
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
    name_commands(&mut engine, declared);
    engine
}

/// The functions with which Scheme declares where buffers are shown.
fn register_display(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%declare-display-rule!",
        move |name: String,
              kind: String,
              value: String,
              places: Vec<String>,
              size: isize,
              focus: bool| {
            if name.trim().is_empty() {
                return Err("a display rule needs a name".to_owned());
            }
            let places: Vec<Placement> = places
                .iter()
                .map(|place| Placement::named(place))
                .collect::<Result<_, _>>()?;
            if places.is_empty() {
                return Err(format!("the rule {name} needs a place to show buffers"));
            }
            // Nought stands for no size.
            let size = match size {
                0 => None,
                1..=99 => Some(size as u8),
                _ => return Err(format!("a size is a percent from 1 to 99, not {size}")),
            };
            let matcher = BufferMatch::written(&kind, &value)?;
            lock(&theirs).rules.push(RuleChange::Declare(Rule {
                name,
                matcher,
                places,
                size,
                focus,
            }));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%remove-display-rule!", move |name: String| {
        lock(&theirs).rules.push(RuleChange::Remove(name));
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
            if [MINIBUFFER, SEARCH_KEYS, ARGUMENT_KEYS].contains(&name.as_str()) {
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
        "%declare-mode-files!",
        move |pattern: String, mode: String| {
            let change = ModeChange::Files { pattern, mode };
            lock(&theirs).modes.push(change);
        },
    );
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
        defined
            .or_else(|| sources::helper(&name))
            .map(|source| vec![source.place, source.text])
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
fn name_commands(engine: &mut Engine, declared: &Mutex<Declared>) {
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
    lock(declared).defined.extend(named.into_iter().cloned());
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
        hooks => ("%run-hooks", hooks.into_steelval()),
    };
    let given = given.map_err(|error| error.to_string())?;
    let context = Context::new(call);
    let argument = context
        .clone()
        .into_steelval()
        .map_err(|error| error.to_string())?;
    let result = engine.call_function_by_name_with_args(function, vec![given, argument]);
    // Closed whether the command succeeded or not.
    let outcome = context.close();
    result.map_err(|error| error.to_string())?;
    outcome
}

/// Runs a user's code, in which defining a name again changes what is already there,
/// and returns the value of its last form, unless that was a definition made so.
fn run_code(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    code: String,
) -> Result<Option<SteelVal>, steel::SteelErr> {
    let found = sources::definitions(&code, "your code");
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

/// Evaluates code as a call: with `cx` standing for its context, and its last value
/// said.
fn evaluate_in(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    call: ScriptCall,
    code: String,
) -> Result<vyne_core::ScriptOutcome, String> {
    let context = Context::new(call);
    let argument = context
        .clone()
        .into_steelval()
        .map_err(|error| error.to_string())?;
    // It stays defined afterwards, but stops working with the call.
    engine.register_value("cx", argument);
    let result = run_code(engine, declared, code);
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
