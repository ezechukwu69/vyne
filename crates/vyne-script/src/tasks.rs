//! The tasks scripts start: Scheme that runs beside commands, on a few threads of the
//! same engine. Rust keeps their numbers, names and results, and the queue the threads
//! wait on; their procedures and threads stay in `tasks.scm`, so that Rust keeps no
//! Scheme value. See `docs/decisions/0011-tasks.md`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{Event, SessionId};

use crate::runtime::{Report, lock};

/// The most threads that run tasks: the most the heap soak covers.
const WORKERS: usize = 3;
/// The most tasks that may be waiting or running.
const MOST: usize = 100;

struct Task {
    session: SessionId,
    name: String,
    /// The command that gets the result.
    command: String,
    /// The worker running it, once one is.
    worker: Option<u64>,
}

#[derive(Default)]
struct State {
    last_task: u64,
    last_worker: u64,
    tasks: BTreeMap<u64, Task>,
    /// Those ready to be run, the first to be taken first.
    queue: VecDeque<u64>,
    /// The workers that may take tasks. One no longer here is to end.
    workers: BTreeSet<u64>,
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
        if state.tasks.len() >= MOST {
            return Err(format!("there are {MOST} tasks already"));
        }
        state.last_task += 1;
        let id = state.last_task;
        let task = Task {
            session: SessionId(session),
            name,
            command,
            worker: None,
        };
        state.tasks.insert(id, task);
        Ok(id)
    }

    /// Queues a task, whose procedure Scheme has now put where a worker finds it.
    fn ready(&self, id: u64) {
        let mut state = lock(&self.state);
        if state.tasks.contains_key(&id) {
            state.queue.push_back(id);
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
        let task = lock(&self.state).tasks.remove(&id);
        if let Some(task) = task {
            self.tell(task, result);
        }
    }

    /// Reports a task's end. Not under the lock.
    fn tell(&self, task: Task, result: Result<Vec<String>, String>) {
        (self.report)(Event::TaskFinished {
            session: task.session,
            command: task.command,
            name: task.name,
            result,
        });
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
        theirs.next(unsigned(worker)).map(signed)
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
        task.map(|task| task.name.clone())
    });
}
