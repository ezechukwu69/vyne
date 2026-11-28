//! Vyne's Scheme: an engine with the helpers and the prelude, on its own thread,
//! running the commands the core asks for.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};

use steel::rvals::IntoSteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{Binding, Definition, Event, Key, Runs, ScriptCall, Setting, StyleChange, Ticket};

use crate::context::Context;
use crate::documentation::Documentation;
use crate::helpers;
use crate::host::{JobError, JobId, ScriptThread};
use crate::style;

/// What every engine loads, in order: what Scheme defines things with, then Vyne's
/// own themes and settings, then its commands and keys.
const SOURCES: [&str; 4] = [
    include_str!("prelude.scm"),
    include_str!("theme.scm"),
    include_str!("commands.scm"),
    include_str!("internal.scm"),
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
    /// Every function documented from Scheme, by name.
    functions: BTreeMap<String, Documentation>,
}

pub(crate) type Shared<T> = Arc<Mutex<T>>;

pub(crate) fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing is left half changed by a panic: each change is one insertion.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

type Report = Arc<dyn Fn(Event) + Send + Sync>;

/// The script side of the editor. It reports to the core with events: the commands
/// scripts define and the keys they bind, then the outcome of each call.
pub struct Runtime {
    thread: ScriptThread,
    /// The job of each call not yet reported.
    calls: Shared<BTreeMap<Ticket, Option<JobId>>>,
    declared: Shared<Declared>,
    report: Report,
}

impl Runtime {
    /// Starts the thread and waits for its engine to be ready. `report` is called on
    /// that thread and must only pass events on.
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
        let thread = ScriptThread::spawn(move || engine(&theirs, &mut extend))?;
        let mut runtime = Self {
            thread,
            calls: Shared::default(),
            declared,
            report: Arc::new(report),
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
        let job = self.thread.submit(
            move |engine| call_command(engine, call),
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
    ) {
        let (declared, report) = (Arc::clone(&self.declared), Arc::clone(&self.report));
        self.thread.submit(
            move |engine| {
                engine
                    .run(code)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            },
            move |answer| {
                send_definitions(&declared, &report);
                done(answer.unwrap_or_else(|error| Err(format!("{error:?}"))));
            },
        );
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
    let (definitions, bindings, changes) = {
        let mut declared = lock(declared);
        (
            std::mem::take(&mut declared.commands),
            std::mem::take(&mut declared.bindings),
            std::mem::take(&mut declared.styles),
        )
    };
    if !changes.is_empty() {
        report(Event::Restyle { changes });
    }
    if !definitions.is_empty() {
        report(Event::Define { definitions });
    }
    if !bindings.is_empty() {
        report(Event::Bind { bindings });
    }
}

/// A new engine. Whatever an earlier one declared and had not reported went with it.
fn engine(declared: &Shared<Declared>, extend: &mut dyn FnMut(&mut Engine)) -> Engine {
    *lock(declared) = Declared::default();
    let mut engine = Engine::new();
    helpers::register(&mut engine);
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
                    name,
                    description,
                    category,
                    example,
                    interactive: true,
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

    extend(&mut engine);
    for source in SOURCES {
        engine.run(source).expect("Vyne's own Scheme loads");
    }
    name_commands(&mut engine, declared);
    engine
}

/// Gives each of Vyne's own commands as a value under its name, for keys to be bound
/// to, unless Scheme already has something of that name.
fn name_commands(engine: &mut Engine, declared: &Mutex<Declared>) {
    let names: Vec<String> = lock(declared)
        .commands
        .iter()
        .map(|command| command.name.clone())
        .collect();
    let definitions: String = names
        .iter()
        .filter(|name| engine.extract_value(name).is_err())
        .map(|name| format!("(define {name} (%command \"{name}\"))\n"))
        .collect();
    engine
        .run(definitions)
        .expect("a command's name can name its value");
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

fn document(declared: &mut Declared, function: Documentation) -> Result<(), String> {
    if let Some(part) = function.missing() {
        return Err(format!("{:?} needs a {part}", function.name));
    }
    declared.functions.insert(function.name.clone(), function);
    Ok(())
}

fn call_command(engine: &mut Engine, call: ScriptCall) -> Result<vyne_core::ScriptOutcome, String> {
    let name = call
        .command
        .clone()
        .into_steelval()
        .map_err(|error| error.to_string())?;
    let context = Context::new(call);
    let argument = context
        .clone()
        .into_steelval()
        .map_err(|error| error.to_string())?;
    let result = engine.call_function_by_name_with_args("%run-command", vec![name, argument]);
    // Closed whether the command succeeded or not.
    let outcome = context.close();
    result.map_err(|error| error.to_string())?;
    outcome
}
