//! Vyne's Scheme: an engine with the helpers and the prelude, on its own thread,
//! running the commands the core asks for.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};

use steel::rvals::IntoSteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{Definition, Event, ScriptCall, Ticket};

use crate::context::Context;
use crate::documentation::Documentation;
use crate::helpers;
use crate::host::{JobError, JobId, ScriptThread};

const PRELUDE: &str = include_str!("prelude.scm");

/// What the Scheme code has declared. Only plain data: Rust keeps no Scheme values.
#[derive(Default)]
struct Declared {
    /// Commands the core has not been told of.
    commands: Vec<Definition>,
    /// Every function documented from Scheme, by name.
    functions: BTreeMap<String, Documentation>,
}

type Shared<T> = Arc<Mutex<T>>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing is left half changed by a panic: each change is one insertion.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

type Report = Arc<dyn Fn(Event) + Send + Sync>;

/// The script side of the editor. It reports to the core with events: the commands
/// scripts define, then the outcome of each call.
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
    /// before the prelude is loaded.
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
        // This also tells the core of any commands the prelude has.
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

fn send_definitions(declared: &Mutex<Declared>, report: &Report) {
    let definitions = std::mem::take(&mut lock(declared).commands);
    if !definitions.is_empty() {
        report(Event::Define { definitions });
    }
}

/// A new engine. Whatever an earlier one declared went with it.
fn engine(declared: &Shared<Declared>, extend: &mut dyn FnMut(&mut Engine)) -> Engine {
    *lock(declared) = Declared::default();
    let mut engine = Engine::new();
    helpers::register(&mut engine);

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
            let mut declared = lock(&theirs);
            document(
                &mut declared,
                Documentation {
                    name: name.clone(),
                    category: category.clone(),
                    arguments: "cx".to_owned(),
                    description: description.clone(),
                    example: example.clone(),
                },
            )?;
            declared.commands.push(Definition {
                name,
                description,
                category,
                example,
                interactive: true,
            });
            Ok::<(), String>(())
        },
    );

    extend(&mut engine);
    engine.run(PRELUDE).expect("the prelude loads");
    engine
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
