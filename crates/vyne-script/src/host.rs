//! The thread that owns the Scheme engine.
//!
//! It follows the host rules of `docs/decisions/0001-scheme-runtime.md`: the engine
//! is created on the thread that uses it and is never moved or cloned, the thread
//! waits for work at a safepoint, an interrupt is cleared once the job it was aimed
//! at has ended, and an engine that panicked is replaced.

use std::collections::BTreeSet;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use steel::steel_vm::ThreadStateController;
use steel::steel_vm::engine::Engine;

/// Scheme and its compiler recurse; this is what a main thread usually has.
const STACK: usize = 8 * 1024 * 1024;

/// One piece of work given to the thread. Later jobs have greater numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct JobId(u64);

/// Why a job has no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobError {
    /// It was interrupted, perhaps before it started.
    Interrupted,
    /// It panicked. The engine has been replaced, so definitions made since the
    /// setup are gone.
    Panicked,
    /// The thread is shutting down or has died.
    Stopped,
}

/// A job's code and the receiver of its answer. Dropping one that was never answered
/// answers it with [`JobError::Stopped`], so that every job gets exactly one answer.
struct Pending<T, R, D>
where
    D: FnOnce(Result<T, JobError>),
{
    run: Option<R>,
    result: Option<T>,
    done: Option<D>,
}

trait Task: Send {
    fn run(&mut self, engine: &mut Engine);
    fn finish(self: Box<Self>, error: Option<JobError>);
}

impl<T, R, D> Task for Pending<T, R, D>
where
    T: Send,
    R: FnOnce(&mut Engine) -> T + Send,
    D: FnOnce(Result<T, JobError>) + Send,
{
    fn run(&mut self, engine: &mut Engine) {
        let run = self.run.take().expect("a job runs once");
        self.result = Some(run(engine));
    }

    fn finish(mut self: Box<Self>, error: Option<JobError>) {
        let answer = match error {
            Some(error) => Err(error),
            None => Ok(self.result.take().expect("a job that ran has a result")),
        };
        if let Some(done) = self.done.take() {
            done(answer);
        }
    }
}

impl<T, R, D> Drop for Pending<T, R, D>
where
    D: FnOnce(Result<T, JobError>),
{
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            done(Err(JobError::Stopped));
        }
    }
}

struct Job {
    id: JobId,
    task: Box<dyn Task>,
}

#[derive(Default)]
struct State {
    last_submitted: u64,
    /// Jobs up to this number have been taken up.
    last_started: u64,
    /// The job being run, and whether it has been interrupted.
    running: Option<(JobId, bool)>,
    /// Jobs not yet started that are not to be.
    cancelled: BTreeSet<JobId>,
    controller: Option<ThreadStateController>,
    stopping: bool,
}

#[derive(Default)]
struct Shared(Mutex<State>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing that can panic runs while the lock is held.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A handle to the thread. Dropping it interrupts the running job and cancels the
/// rest, without waiting for the thread to end.
pub struct ScriptThread {
    jobs: Sender<Job>,
    shared: Arc<Shared>,
}

impl ScriptThread {
    /// Starts the thread. `setup` makes its engine, with helpers registered and code
    /// loaded; it runs on the thread, and again if the engine has to be replaced.
    pub fn spawn(setup: impl FnMut() -> Engine + Send + 'static) -> io::Result<Self> {
        let (jobs, receiver) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let theirs = Arc::clone(&shared);
        thread::Builder::new()
            .name("vyne-script".to_owned())
            .stack_size(STACK)
            .spawn(move || work(setup, &receiver, &theirs))?;
        Ok(Self { jobs, shared })
    }

    /// Queues a job. `done` is called exactly once, normally on the script thread,
    /// so it should only pass the answer on.
    pub fn submit<T: Send + 'static>(
        &self,
        run: impl FnOnce(&mut Engine) -> T + Send + 'static,
        done: impl FnOnce(Result<T, JobError>) + Send + 'static,
    ) -> JobId {
        let task = Box::new(Pending {
            run: Some(run),
            result: None,
            done: Some(done),
        });
        let (id, refused) = {
            let mut state = self.shared.lock();
            state.last_submitted += 1;
            let id = JobId(state.last_submitted);
            // Sending under the lock keeps the queue in the order of the numbers.
            (id, self.jobs.send(Job { id, task }).err())
        };
        // A dead thread answers here, outside the lock.
        drop(refused);
        id
    }

    /// Stops a job: now if it is running, or before it starts. A job that has ended
    /// is left alone. Does not wait.
    ///
    /// Only Scheme code can be interrupted; a Rust helper runs until it returns.
    pub fn interrupt(&self, job: JobId) {
        interrupt(&self.shared, job);
    }
}

impl Drop for ScriptThread {
    fn drop(&mut self) {
        let running = {
            let mut state = self.shared.lock();
            state.stopping = true;
            state.running.map(|(id, _)| id)
        };
        if let Some(id) = running {
            interrupt(&self.shared, id);
        }
    }
}

fn interrupt(shared: &Shared, job: JobId) {
    // Holding the lock means the job cannot end and another begin between the
    // check and the interrupt.
    let mut state = shared.lock();
    match state.running {
        Some((running, _)) if running == job => {
            state.running = Some((job, true));
            if let Some(controller) = &state.controller {
                controller.interrupt();
            }
        }
        _ => {
            if job.0 > state.last_started && job.0 <= state.last_submitted {
                state.cancelled.insert(job);
            }
        }
    }
}

fn work(mut setup: impl FnMut() -> Engine, jobs: &Receiver<Job>, shared: &Shared) {
    let mut engine = setup();
    shared.lock().controller = Some(engine.get_thread_state_controller());
    // Waiting at a safepoint lets other Scheme threads collect garbage.
    while let Ok(Job { id, mut task }) = engine.enter_safepoint(|| jobs.recv()) {
        let refusal = {
            let mut state = shared.lock();
            state.last_started = id.0;
            if state.stopping {
                Some(JobError::Stopped)
            } else if state.cancelled.remove(&id) {
                Some(JobError::Interrupted)
            } else {
                state.running = Some((id, false));
                None
            }
        };
        if refusal.is_some() {
            task.finish(refusal);
            continue;
        }
        let ran = panic::catch_unwind(AssertUnwindSafe(|| task.run(&mut engine)));
        let interrupted = {
            let mut state = shared.lock();
            let interrupted = state.running.take().is_some_and(|(_, was)| was);
            if interrupted && let Some(controller) = &state.controller {
                controller.clear_interrupt();
            }
            interrupted
        };
        let error = match &ran {
            _ if interrupted => Some(JobError::Interrupted),
            Err(_) => Some(JobError::Panicked),
            Ok(()) => None,
        };
        task.finish(error);
        if ran.is_err() {
            shared.lock().controller = None;
            // What a panic left behind is not safe even to drop.
            std::mem::forget(std::mem::replace(&mut engine, setup()));
            shared.lock().controller = Some(engine.get_thread_state_controller());
        }
    }
}
