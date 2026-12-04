//! The tasks scripts start: Scheme that runs beside commands, on a few threads of the
//! same engine. Rust keeps their numbers, names and results, and the queue the threads
//! wait on; their procedures and threads stay in `tasks.scm`, so that Rust keeps no
//! Scheme value. See `docs/decisions/0011-tasks.md`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{Candidate, Event, RequestId, SessionId, Ticket};

use crate::context::{Context, candidates};
use crate::runtime::{Report, lock};

/// The most threads that run tasks: the most the heap soak covers.
const WORKERS: usize = 3;
/// The most tasks of commands that may be waiting or running. Those that find a
/// prompt's candidates do not count: there is at most one for each prompt.
const MOST: usize = 100;

/// What a task is for.
enum Purpose {
    /// A command started it, and another is given its result.
    Command {
        session: SessionId,
        name: String,
        command: String,
    },
    /// It finds a prompt's candidates.
    Candidates(RequestId),
    /// It asks a procedure about text for the core: a font lock rule's about lines, or
    /// a matching style's about candidates.
    Matching {
        request: RequestId,
        /// When a worker took it.
        taken: Option<Instant>,
    },
    /// It runs a hook that follows typing, with a command's context of its own.
    Hook {
        ticket: Ticket,
        context: Context,
        /// When a worker took it.
        taken: Option<Instant>,
    },
}

struct Task {
    purpose: Purpose,
    /// The worker running it, once one is.
    worker: Option<u64>,
}

impl Task {
    /// What the list of tasks calls it, if it is in that list.
    fn listed(&self) -> Option<&str> {
        match &self.purpose {
            Purpose::Command { name, .. } => Some(name),
            Purpose::Candidates(_) | Purpose::Matching { .. } | Purpose::Hook { .. } => None,
        }
    }
}

#[derive(Default)]
struct State {
    last_task: u64,
    last_worker: u64,
    last_source: u64,
    tasks: BTreeMap<u64, Task>,
    /// Those ready to be run, the first to be taken first.
    queue: VecDeque<u64>,
    /// The workers that may take tasks. One no longer here is to end.
    workers: BTreeSet<u64>,
    /// Tasks taken out of the table whose end is being reported: shortly, no more.
    telling: usize,
}

impl State {
    fn add(&mut self, purpose: Purpose) -> u64 {
        self.last_task += 1;
        let task = Task {
            purpose,
            worker: None,
        };
        self.tasks.insert(self.last_task, task);
        self.last_task
    }
}

thread_local! {
    /// The task this thread is at, if it is a worker at one.
    static AT: RefCell<Option<(Weak<Tasks>, u64)>> = const { RefCell::new(None) };
}

/// Whether what this thread is doing is still wanted: false once the task it is at has
/// been dropped. For helpers that take long, which an interrupt does not stop.
pub(crate) fn wanted() -> bool {
    AT.with_borrow(|at| match at {
        Some((tasks, id)) => tasks
            .upgrade()
            .is_some_and(|tasks| lock(&tasks.state).tasks.contains_key(id)),
        None => true,
    })
}

/// Whether this thread is a worker at a task, as one that may wait on a slow helper.
pub(crate) fn on_task() -> bool {
    AT.with_borrow(Option::is_some)
}

pub(crate) struct Tasks {
    state: Mutex<State>,
    /// Told when there is a task to take, or a worker is to end.
    changed: Condvar,
    report: Report,
}

impl Tasks {
    pub(crate) fn new(report: Report) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            report,
        })
    }

    fn new_task(&self, session: u64, name: String, command: String) -> Result<u64, String> {
        let mut state = lock(&self.state);
        let counted = state.tasks.values().filter(|task| task.listed().is_some());
        if counted.count() >= MOST {
            return Err(format!("there are {MOST} tasks already"));
        }
        let session = SessionId(session);
        Ok(state.add(Purpose::Command {
            session,
            name,
            command,
        }))
    }

    /// A task to run a hook in a context, whose end is reported for the ticket.
    pub(crate) fn new_hook(&self, ticket: Ticket, context: Context) -> u64 {
        lock(&self.state).add(Purpose::Hook {
            ticket,
            context,
            taken: None,
        })
    }

    /// A task to ask a procedure about text for the core.
    pub(crate) fn new_matching(&self, request: RequestId) -> u64 {
        lock(&self.state).add(Purpose::Matching {
            request,
            taken: None,
        })
    }

    /// Whether anything with a time limit, a hook or a font lock rule's procedure, is
    /// waiting or running.
    pub(crate) fn hooks_running(&self) -> bool {
        let state = lock(&self.state);
        let mut tasks = state.tasks.values();
        tasks.any(|task| {
            matches!(
                task.purpose,
                Purpose::Hook { .. } | Purpose::Matching { .. }
            )
        })
    }

    /// Drops the hooks that have run longer than a limit, reports each as failed and
    /// gives the workers that were running them, which are to end.
    pub(crate) fn overrun(&self, limit: Duration) -> Vec<u64> {
        let late: Vec<u64> = {
            let state = lock(&self.state);
            let late = state.tasks.iter().filter(|(_, task)| {
                matches!(
                    task.purpose,
                    Purpose::Hook { taken: Some(at), .. }
                    | Purpose::Matching { taken: Some(at), .. }
                        if at.elapsed() >= limit
                )
            });
            late.map(|(&id, _)| id).collect()
        };
        let mut workers = Vec::new();
        for id in late {
            // It may have ended since.
            let task = {
                let mut state = lock(&self.state);
                let task = state.tasks.remove(&id);
                if let Some(worker) = task.as_ref().and_then(|task| task.worker) {
                    state.workers.remove(&worker);
                    workers.push(worker);
                    self.changed.notify_all();
                }
                task
            };
            if let Some(task) = task {
                self.tell(task, Err(format!("ran longer than {limit:?}")));
            }
        }
        workers
    }

    /// Reports a hook that could not be started.
    pub(crate) fn failed(&self, id: u64, why: String) {
        self.finished(id, Err(why));
    }

    /// Queues a task, whose procedure Scheme has now put where a worker finds it.
    fn ready(&self, id: u64) {
        let mut state = lock(&self.state);
        if let Some(task) = state.tasks.get(&id) {
            // Somebody is waiting to choose: before the work commands started.
            if matches!(task.purpose, Purpose::Candidates(_)) {
                state.queue.push_front(id);
            } else {
                state.queue.push_back(id);
            }
            self.changed.notify_all();
        }
    }

    /// Waits for a task for a worker, and gives its number, or `None` once the
    /// worker is to end.
    fn next(&self, worker: u64) -> Option<u64> {
        let mut state = lock(&self.state);
        loop {
            if !state.workers.contains(&worker) {
                return None;
            }
            if let Some(id) = state.queue.pop_front() {
                let task = state.tasks.get_mut(&id).expect("what is queued is a task");
                task.worker = Some(worker);
                if let Purpose::Hook { taken, .. } | Purpose::Matching { taken, .. } =
                    &mut task.purpose
                {
                    *taken = Some(Instant::now());
                }
                return Some(id);
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Takes in what a task came to, unless it has been cancelled.
    fn finished(&self, id: u64, result: Result<Vec<String>, String>) {
        let task = {
            let mut state = lock(&self.state);
            let task = state.tasks.remove(&id);
            state.telling += usize::from(task.is_some());
            task
        };
        if let Some(task) = task {
            self.tell(task, result);
            lock(&self.state).telling -= 1;
        }
    }

    /// Whether a task named from `prefix` is waiting or running, or a task's end is
    /// being reported. For tests, which wait for what a task reads.
    pub(crate) fn busy(&self, prefix: &str) -> bool {
        let state = lock(&self.state);
        state.telling > 0
            || state
                .tasks
                .values()
                .any(|task| task.listed().is_some_and(|name| name.starts_with(prefix)))
    }

    /// Takes in the candidates a task found, unless it has been cancelled.
    fn found(&self, id: u64, found: Vec<Candidate>) {
        let task = lock(&self.state).tasks.remove(&id);
        if let Some(Task {
            purpose: Purpose::Candidates(request),
            ..
        }) = task
        {
            let result = Ok(found);
            (self.report)(Event::Completed { request, result });
        }
    }

    /// Reports a task's end. Not under the lock.
    fn tell(&self, task: Task, result: Result<Vec<String>, String>) {
        (self.report)(match task.purpose {
            Purpose::Command {
                session,
                name,
                command,
            } => Event::TaskFinished {
                session,
                command,
                name,
                result,
            },
            // Candidates are given by `found`: what ends here has none.
            Purpose::Candidates(request) => Event::Completed {
                request,
                result: result.map(|_| Vec::new()),
            },
            Purpose::Matching { request, .. } => Event::Matched { request, result },
            Purpose::Hook {
                ticket, context, ..
            } => {
                // Closed whether it succeeded or not.
                let outcome = context.close();
                let result = result.and(outcome);
                Event::ScriptDone { ticket, result }
            }
        });
    }

    /// Drops the task finding the candidates asked for, as [`Tasks::cancel`] does.
    fn cancel_candidates(&self, request: RequestId) -> Option<Option<u64>> {
        let id = {
            let state = lock(&self.state);
            let mut tasks = state.tasks.iter();
            tasks.find_map(|(&id, task)| match task.purpose {
                Purpose::Candidates(asked) if asked == request => Some(id),
                _ => None,
            })
        };
        id.and_then(|id| self.cancel(id))
    }

    /// Drops a task. `None` if there is none of the number; otherwise the worker
    /// running it, which is to end, if one was.
    fn cancel(&self, id: u64) -> Option<Option<u64>> {
        let mut state = lock(&self.state);
        let task = state.tasks.remove(&id)?;
        state.queue.retain(|&queued| queued != id);
        if let Some(worker) = task.worker {
            state.workers.remove(&worker);
            self.changed.notify_all();
        }
        Some(task.worker)
    }

    /// The number of a new worker, if another is wanted.
    fn new_worker(&self) -> Option<u64> {
        let mut state = lock(&self.state);
        if state.workers.len() >= WORKERS {
            return None;
        }
        state.last_worker += 1;
        let worker = state.last_worker;
        state.workers.insert(worker);
        Some(worker)
    }

    /// Forgets a worker that has ended by itself, and reports the task it was at.
    fn lost(&self, worker: u64) {
        let task = {
            let mut state = lock(&self.state);
            state.workers.remove(&worker);
            let running = state.tasks.iter();
            let id = running
                .filter(|(_, task)| task.worker == Some(worker))
                .map(|(&id, _)| id)
                .next();
            id.and_then(|id| state.tasks.remove(&id))
        };
        if let Some(task) = task {
            self.tell(task, Err("its thread stopped".to_owned()));
        }
    }

    /// Ends every worker, and gives back the tasks there were.
    fn clear(&self) -> Vec<Task> {
        let mut state = lock(&self.state);
        state.workers.clear();
        state.queue.clear();
        self.changed.notify_all();
        std::mem::take(&mut state.tasks).into_values().collect()
    }

    /// Fails every task, as when the engine that holds their procedures is replaced.
    pub(crate) fn abandon(&self, why: &str) {
        for task in self.clear() {
            self.tell(task, Err(why.to_owned()));
        }
    }

    /// Ends every worker that is waiting, without a word: there is nobody to tell.
    pub(crate) fn close(&self) {
        self.clear();
    }
}

/// A number as Scheme counts. Those of tasks and workers stay small.
fn signed(number: u64) -> isize {
    isize::try_from(number).unwrap_or(isize::MAX)
}

/// A number from Scheme. One below nought names nothing, as nought does.
fn unsigned(number: isize) -> u64 {
    u64::try_from(number).unwrap_or(0)
}

/// The functions `tasks.scm` is written with.
pub(crate) fn register(engine: &mut Engine, tasks: &Arc<Tasks>) {
    let theirs = Arc::clone(tasks);
    engine.register_fn(
        "%task-new!",
        move |session: isize, name: String, command: String| {
            let id = theirs.new_task(unsigned(session), name, command);
            id.map(signed)
        },
    );
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-ready!", move |id: isize| {
        theirs.ready(unsigned(id));
    });
    let theirs = Arc::clone(tasks);
    // Steel lets a collection go ahead while a thread waits in here.
    engine.register_fn("%task-next!", move |worker: isize| {
        let id = theirs.next(unsigned(worker));
        AT.set(id.map(|id| (Arc::downgrade(&theirs), id)));
        id.map(signed)
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-done!", move |id: isize, result: Vec<String>| {
        theirs.finished(unsigned(id), Ok(result));
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-failed!", move |id: isize, error: String| {
        theirs.finished(unsigned(id), Err(error));
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-cancel!", move |id: isize| {
        let cancelled = theirs.cancel(unsigned(id));
        // Nought is no worker's number.
        cancelled.map(|worker| worker.map_or(0, signed))
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-worker!", move || theirs.new_worker().map(signed));
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-lost!", move |worker: isize| {
        theirs.lost(unsigned(worker));
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-ids", move || {
        let state = lock(&theirs.state);
        state.tasks.keys().map(|&id| signed(id)).collect::<Vec<_>>()
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn("%task-name", move |id: isize| {
        let state = lock(&theirs.state);
        let task = state.tasks.get(&unsigned(id));
        task.and_then(Task::listed).map(str::to_owned)
    });
    register_sources(engine, tasks);
}

/// The functions with which `tasks.scm` finds prompts' candidates.
fn register_sources(engine: &mut Engine, tasks: &Arc<Tasks>) {
    let theirs = Arc::clone(tasks);
    // Counted here, so that an engine that replaces another gives no number twice.
    engine.register_fn("%source-number!", move || {
        let mut state = lock(&theirs.state);
        state.last_source += 1;
        signed(state.last_source)
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn("%source-task-new!", move |request: isize| {
        let request = RequestId(unsigned(request));
        signed(lock(&theirs.state).add(Purpose::Candidates(request)))
    });
    let theirs = Arc::clone(tasks);
    engine.register_fn(
        "%source-found!",
        move |id: isize, found: Vec<Vec<String>>| {
            theirs.found(unsigned(id), candidates(found)?);
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(tasks);
    engine.register_fn("%source-task-cancel!", move |request: isize| {
        let cancelled = theirs.cancel_candidates(RequestId(unsigned(request)));
        cancelled.map(|worker| worker.map_or(0, signed))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_task_is_no_longer_wanted() {
        assert!(wanted());
        let tasks = Tasks::new(Arc::new(|_| {}));
        let id = tasks.new_task(1, "git".to_owned(), "say".to_owned());
        let id = id.unwrap();
        AT.set(Some((Arc::downgrade(&tasks), id)));
        assert!(wanted());
        tasks.cancel(id);
        assert!(!wanted());
        AT.set(None);
    }
}
