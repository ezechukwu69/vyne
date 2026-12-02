//! The commands an ACP v1 agent asks Vyne to run (`terminal/create` and the rest). Each runs
//! as a child of Vyne's with its output kept to a limit; v2 has no such API, so this is v1's.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

/// The most output kept when the agent names no limit.
const OUTPUT: usize = 1024 * 1024;

#[derive(Default)]
struct Inner {
    output: Vec<u8>,
    truncated: bool,
    /// Set when the process has ended: its code, or None when a signal ended it.
    exit: Option<Option<i32>>,
}

pub struct Terminal {
    inner: Arc<(Mutex<Inner>, Condvar)>,
    child: Arc<Mutex<Child>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Terminal {
    pub fn start(
        command: &str,
        args: &[String],
        env: &[(String, String)],
        cwd: &Path,
        limit: Option<usize>,
    ) -> std::io::Result<Self> {
        let mut child = Command::new(command)
            .args(args)
            .envs(env.iter().map(|(n, v)| (n, v)))
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let limit = limit.unwrap_or(OUTPUT).min(OUTPUT * 8);
        let inner: Arc<(Mutex<Inner>, Condvar)> = Arc::default();
        let readers: Vec<_> = [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        .map(|mut stream| {
            let inner = Arc::clone(&inner);
            thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut kept = lock(&inner.0);
                    let room = limit.saturating_sub(kept.output.len());
                    kept.output.extend_from_slice(&chunk[..n.min(room)]);
                    kept.truncated |= n > room;
                }
            })
        })
        .collect();
        let child = Arc::new(Mutex::new(child));
        let waiter = (Arc::clone(&inner), Arc::clone(&child));
        thread::spawn(move || {
            let status = loop {
                match lock(&waiter.1).try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => {}
                    Err(_) => break None,
                }
                thread::sleep(Duration::from_millis(20));
            };
            readers.into_iter().for_each(|r| drop(r.join()));
            lock(&waiter.0.0).exit = Some(status);
            waiter.0.1.notify_all();
        });
        Ok(Self { inner, child })
    }

    /// What it has printed, whether that was cut, and how it ended if it has.
    pub fn output(&self) -> (String, bool, Option<Option<i32>>) {
        let kept = lock(&self.inner.0);
        (
            String::from_utf8_lossy(&kept.output).into_owned(),
            kept.truncated,
            kept.exit,
        )
    }

    /// Waits until it has ended, at most `limit`.
    pub fn wait(&self, limit: Duration) -> Option<Option<i32>> {
        let kept = lock(&self.inner.0);
        let (kept, _) = self
            .inner
            .1
            .wait_timeout_while(kept, limit, |k| k.exit.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        kept.exit
    }

    pub fn kill(&self) {
        let _ = lock(&self.child).kill();
    }
}

/// The terminals of one agent, by the ids it was given.
#[derive(Default)]
pub struct Terminals {
    next: u64,
    all: HashMap<String, Arc<Terminal>>,
}

impl Terminals {
    pub fn add(&mut self, terminal: Terminal) -> String {
        self.next += 1;
        let id = format!("vyne-term-{}", self.next);
        self.all.insert(id.clone(), Arc::new(terminal));
        id
    }

    pub fn get(&self, id: &str) -> Option<Arc<Terminal>> {
        self.all.get(id).cloned()
    }

    pub fn release(&mut self, id: &str) {
        if let Some(terminal) = self.all.remove(id) {
            terminal.kill();
        }
    }

    pub fn kill_all(&mut self) {
        self.all.drain().for_each(|(_, t)| t.kill());
    }
}
