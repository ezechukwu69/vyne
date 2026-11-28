//! Threads that do the jobs that can take long.

use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

type Job = Box<dyn FnOnce() + Send>;

/// A fixed number of threads taking jobs in the order they were given.
pub struct Pool {
    jobs: Sender<Job>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    pub fn new(name: &str, threads: usize) -> io::Result<Self> {
        let (jobs, receiver) = mpsc::channel::<Job>();
        let receiver = Arc::new(Mutex::new(receiver));
        let threads = (0..threads.max(1))
            .map(|number| {
                let receiver = Arc::clone(&receiver);
                thread::Builder::new()
                    .name(format!("vyne-{name}-{number}"))
                    .spawn(move || {
                        loop {
                            // The lock is given up before the job is done.
                            let job = receiver
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .recv();
                            let Ok(job) = job else { return };
                            // A job answers for its own failure; the thread goes on.
                            let _ = panic::catch_unwind(AssertUnwindSafe(job));
                        }
                    })
            })
            .collect::<io::Result<_>>()?;
        Ok(Self { jobs, threads })
    }

    pub fn submit(&self, job: impl FnOnce() + Send + 'static) {
        // The threads end only once the pool is gone.
        let _ = self.jobs.send(Box::new(job));
    }

    /// Waits until every job given has been done.
    pub fn finish(self) {
        drop(self.jobs);
        for thread in self.threads {
            let _ = thread.join();
        }
    }
}
