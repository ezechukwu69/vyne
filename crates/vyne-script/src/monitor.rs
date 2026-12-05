//! The processes Vyne has started, and what each uses (M30). Whoever starts one says what
//! it is and what it is for; the monitor view asks for figures only while it is open,
//! one `ps` at a time, so nothing is read when nobody looks. See
//! `docs/features/process-monitor.md`.
//!
//! Figures come from `ps`, which macOS and Linux both have, so no crate is added and no
//! `unsafe` is needed. Per-process GPU use cannot be read from it: see [`GPU`].

use std::collections::HashMap;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, kill_process_group, test_kill_process};

/// Why there is no GPU figure. No per-process GPU use is read: macOS has none without
/// privileges (`powermetrics` needs root; `ioreg` gives the machine's whole), and
/// Linux has it only from each vendor's own tool.
pub const GPU: &str = "GPU use per process cannot be read here: macOS gives it only to \
                       root, and Linux only through each maker's own tool";
/// The most processes shown, with those started under them.
const ROWS: usize = 500;
/// How deep what a process started is followed.
const DEPTH: usize = 6;
/// How long a process has to end when asked before it may be made to.
const GRACE: Duration = Duration::from_secs(3);
/// A reading older than this is not compared with the next for CPU use.
const STALE: Duration = Duration::from_secs(10);

/// Whether a process may be stopped from the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// It may, and this is what the interface loses meanwhile (empty for nothing).
    Allowed(String),
    /// It may not, for this reason.
    Never(String),
}

/// What a process is, as whoever started it says.
#[derive(Clone, Debug)]
pub struct Tracked {
    pub pid: u32,
    pub name: String,
    /// What kind of thing it is: "language server", "git", "script process", "server".
    pub kind: String,
    /// What started it.
    pub started_by: String,
    /// What it is for.
    pub why: String,
    /// Whether it leads a group of its own, which is signalled whole.
    pub group: bool,
    pub stop: Stop,
}

struct Entry {
    tracked: Tracked,
    /// When the system says it started, as first seen: a number given to another
    /// process later is not this one.
    born: Option<String>,
    /// When it was asked to end.
    asked: Option<Instant>,
    /// When it was tracked: a reading taken before then cannot show it yet.
    added: Instant,
}

struct State {
    tracked: Vec<Entry>,
    /// HTTP requests running: a number and "METHOD host".
    requests: Vec<(u64, String)>,
    /// CPU seconds of each process at the last reading, and when.
    before: Option<(Instant, HashMap<u32, f64>)>,
    last: Totals,
}

static STATE: Mutex<State> = Mutex::new(State {
    tracked: Vec::new(),
    requests: Vec::new(),
    before: None,
    last: Totals {
        cpu_tenths: 0,
        rss_kib: 0,
        cores: 1,
        count: 0,
    },
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says that this process is one Vyne started. One of the same number replaces it.
pub fn track(tracked: Tracked) {
    let mut state = state();
    state
        .tracked
        .retain(|entry| entry.tracked.pid != tracked.pid);
    state.tracked.push(Entry {
        tracked,
        born: None,
        asked: None,
        added: Instant::now(),
    });
}

/// Says that the process of this number has ended.
pub fn forget(pid: u32) {
    state().tracked.retain(|entry| entry.tracked.pid != pid);
}

/// Lists a Git that is running until the returned guard is dropped. A fetch or clone
/// is a package being fetched; the rest are questions about a repository.
pub(crate) fn list_git(pid: u32, arguments: &[String]) -> Listed {
    let fetching = arguments
        .iter()
        .any(|word| word == "fetch" || word == "clone");
    let (kind, started_by) = match fetching {
        true => ("package fetch", "the package manager"),
        false => ("git", "the editor, reading a repository's state"),
    };
    track(Tracked {
        pid,
        name: "git".to_owned(),
        kind: kind.to_owned(),
        started_by: started_by.to_owned(),
        why: arguments.join(" "),
        group: false,
        stop: Stop::Allowed(match fetching {
            true => "The package is not fetched; the packages that need it wait.".to_owned(),
            false => "The branch and changes shown in the status line are not updated.".to_owned(),
        }),
    });
    Listed(pid)
}

/// Lists a formatter or linter, which leads a group of its own, until the guard drops.
pub(crate) fn list_tool(pid: u32, arguments: &[String]) -> Listed {
    track(Tracked {
        pid,
        name: arguments.first().cloned().unwrap_or_default(),
        kind: "formatter or linter".to_owned(),
        started_by: "the editor, checking or laying out a file".to_owned(),
        why: arguments.join(" "),
        group: true,
        stop: Stop::Allowed("The file is not formatted or linted this time.".to_owned()),
    });
    Listed(pid)
}

/// Lists an HTTP request that is running until the returned guard is dropped. It is a
/// thread of the editor, not a process, so it has no number (0) and no figures; only the
/// method and host are shown, never the path, query or headers.
pub(crate) fn list_request(method: &str, host: &str) -> Requested {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let id = LAST.fetch_add(1, Ordering::Relaxed);
    state().requests.push((id, format!("{method} {host}")));
    Requested(id)
}

pub(crate) struct Requested(u64);

impl Drop for Requested {
    fn drop(&mut self) {
        state().requests.retain(|(id, _)| *id != self.0);
    }
}

/// Lists a program a grammar's build runs: its `git` or C compiler.
pub(crate) fn grammar_build(pid: u32, line: &str) {
    let name = line.split(' ').next().unwrap_or(line);
    let name = std::path::Path::new(name)
        .file_name()
        .map_or(name.into(), |file| file.to_string_lossy());
    track(Tracked {
        pid,
        name: name.into_owned(),
        kind: "grammar build".to_owned(),
        started_by: "the package manager, installing a grammar".to_owned(),
        why: line.to_owned(),
        group: false,
        stop: Stop::Allowed(
            "The grammar is not installed; its language is not highlighted until it is.".to_owned(),
        ),
    });
}

/// A listed process, taken off the list when this ends.
pub(crate) struct Listed(u32);

impl Drop for Listed {
    fn drop(&mut self) {
        forget(self.0);
    }
}

/// One process in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub pid: u32,
    /// How far under a tracked process it is: zero for one Vyne started.
    pub depth: usize,
    pub name: String,
    pub kind: String,
    pub started_by: String,
    pub why: String,
    /// CPU use in tenths of a percent of one core; `None` if it could not be read.
    pub cpu_tenths: Option<u32>,
    pub rss_kib: Option<u64>,
    /// Whether the view may offer to stop it.
    pub stoppable: bool,
    /// Why not, or what is lost if it is.
    pub note: String,
}

/// The sums of a reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Totals {
    pub cpu_tenths: u32,
    pub rss_kib: u64,
    pub cores: u32,
    pub count: u32,
}

/// What `ps` says of one process.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub pid: u32,
    pub parent: u32,
    pub rss_kib: u64,
    /// The system's own average, used when there is no earlier reading to compare.
    pub cpu_percent: f64,
    pub cpu_seconds: f64,
    pub started: String,
    pub name: String,
}

/// CPU time as `ps` prints it: `[D-][H:]M:SS[.ss]`.
fn cpu_seconds(text: &str) -> Option<f64> {
    let (days, rest) = match text.split_once('-') {
        Some((days, rest)) => (days.parse::<f64>().ok()?, rest),
        None => (0.0, text),
    };
    let mut seconds = 0.0;
    for part in rest.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(days * 86_400.0 + seconds)
}

/// Reads the output of `ps -ax -o pid=,ppid=,rss=,pcpu=,time=,lstart=,comm=`: the start
/// is five words, and what follows them is the program, which may hold spaces.
pub fn parse(output: &str) -> Vec<Reading> {
    output
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse().ok()?;
            let parent = words.next()?.parse().ok()?;
            let rss_kib = words.next()?.parse().ok()?;
            let cpu_percent = words.next()?.parse().ok()?;
            let cpu_seconds = cpu_seconds(words.next()?)?;
            let started: Vec<&str> = words.by_ref().take(5).collect();
            if started.len() < 5 {
                return None;
            }
            let program = words.collect::<Vec<_>>().join(" ");
            let name = program.rsplit('/').next().unwrap_or(&program).to_owned();
            Some(Reading {
                pid,
                parent,
                rss_kib,
                cpu_percent,
                cpu_seconds,
                started: started.join(" "),
                name,
            })
        })
        .collect()
}

fn ps(arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("ps")
        .args(arguments)
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| format!("cannot run ps to read figures: {error}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn read() -> Result<Vec<Reading>, String> {
    let columns = "pid=,ppid=,rss=,pcpu=,time=,lstart=,comm=";
    let all = parse(&ps(&["-ax", "-o", columns])?);
    if all.is_empty() {
        return Err("ps printed nothing Vyne could read".to_owned());
    }
    Ok(all)
}

/// The list of every process Vyne started that is still there, each with what it
/// started under it, and the sums. Reads the system once.
pub fn sample() -> Result<(Vec<Row>, Totals), String> {
    let all = read()?;
    Ok(sample_from(&all, Instant::now()))
}

fn sample_from(all: &[Reading], now: Instant) -> (Vec<Row>, Totals) {
    let mut state = state();
    let by_pid: HashMap<u32, &Reading> = all.iter().map(|one| (one.pid, one)).collect();
    let mut children: HashMap<u32, Vec<&Reading>> = HashMap::new();
    for one in all {
        children.entry(one.parent).or_default().push(one);
    }
    let earlier = state
        .before
        .take()
        .filter(|(when, _)| now.duration_since(*when) < STALE);
    // Of whole seconds of CPU time, so that each reading's use is since the last.
    let wall = earlier
        .as_ref()
        .map(|(when, _)| now.duration_since(*when).as_secs_f64());
    let cpu_of = |reading: &Reading| -> u32 {
        let percent = match (&earlier, wall) {
            (Some((_, seen)), Some(wall)) if wall > 0.0 => seen
                .get(&reading.pid)
                .map_or(reading.cpu_percent, |before| {
                    ((reading.cpu_seconds - before) / wall * 100.0).max(0.0)
                }),
            _ => reading.cpu_percent,
        };
        (percent * 10.0).round() as u32
    };
    // One that has ended, or whose number is another's now, is no longer ours.
    state.tracked.retain_mut(|entry| {
        let Some(reading) = by_pid.get(&entry.tracked.pid) else {
            // A reading may predate it (another thread read while it was spawned).
            return entry.born.is_none() && entry.added.elapsed() < Duration::from_secs(5);
        };
        match &entry.born {
            Some(born) => *born == reading.started,
            None => {
                entry.born = Some(reading.started.clone());
                true
            }
        }
    });
    let mut rows = Vec::new();
    let mut seen = HashMap::new();
    let mut totals = Totals {
        cpu_tenths: 0,
        rss_kib: 0,
        cores: cores(),
        count: 0,
    };
    for entry in &state.tracked {
        let tracked = &entry.tracked;
        let Some(reading) = by_pid.get(&tracked.pid) else {
            continue;
        };
        let (stoppable, note) = match &tracked.stop {
            Stop::Allowed(affects) => (true, affects.clone()),
            Stop::Never(why) => (false, why.clone()),
        };
        let mut push = |reading: &Reading, row: Row| {
            if rows.len() >= ROWS {
                return;
            }
            seen.insert(reading.pid, reading.cpu_seconds);
            totals.cpu_tenths += row.cpu_tenths.unwrap_or(0);
            totals.rss_kib += reading.rss_kib;
            totals.count += 1;
            rows.push(row);
        };
        push(
            reading,
            Row {
                pid: tracked.pid,
                depth: 0,
                name: tracked.name.clone(),
                kind: tracked.kind.clone(),
                started_by: tracked.started_by.clone(),
                why: tracked.why.clone(),
                cpu_tenths: Some(cpu_of(reading)),
                rss_kib: Some(reading.rss_kib),
                stoppable,
                note,
            },
        );
        // What it started, depth first, under it.
        let mut pending: Vec<(&Reading, usize, &str)> = children
            .get(&tracked.pid)
            .into_iter()
            .flatten()
            .rev()
            .map(|child| (*child, 1, tracked.name.as_str()))
            .collect();
        while let Some((child, depth, parent)) = pending.pop() {
            if depth > DEPTH || child.pid == tracked.pid {
                continue;
            }
            let own = state
                .tracked
                .iter()
                .any(|other| other.tracked.pid == child.pid);
            if own {
                continue;
            }
            push(
                child,
                Row {
                    pid: child.pid,
                    depth,
                    name: child.name.clone(),
                    kind: "started by a process".to_owned(),
                    started_by: parent.to_owned(),
                    why: String::new(),
                    cpu_tenths: Some(cpu_of(child)),
                    rss_kib: Some(child.rss_kib),
                    stoppable: false,
                    note: format!("stop {parent}, which started it, to end it"),
                },
            );
            for grandchild in children.get(&child.pid).into_iter().flatten().rev() {
                pending.push((*grandchild, depth + 1, child.name.as_str()));
            }
        }
    }
    for (_, what) in &state.requests {
        rows.push(Row {
            pid: 0,
            depth: 0,
            name: "http".to_owned(),
            kind: "http request".to_owned(),
            started_by: "a script's task".to_owned(),
            why: what.clone(),
            cpu_tenths: None,
            rss_kib: None,
            stoppable: false,
            note: "it ends when its time limit passes, or when its task is cancelled".to_owned(),
        });
    }
    state.before = Some((now, seen));
    state.last = totals;
    (rows, totals)
}

fn cores() -> u32 {
    std::thread::available_parallelism().map_or(1, |cores| cores.get() as u32)
}

/// The sums of the latest reading.
pub fn totals() -> Totals {
    state().last
}

/// What will be affected if the process of this number is stopped, empty for nothing, or
/// why it may not be.
pub fn warning(pid: u32) -> Result<String, String> {
    let state = state();
    match state.tracked.iter().find(|entry| entry.tracked.pid == pid) {
        None => Err("Vyne did not start that process, or it has ended".to_owned()),
        Some(entry) => match &entry.tracked.stop {
            Stop::Allowed(affects) => Ok(affects.clone()),
            Stop::Never(why) => Err(why.clone()),
        },
    }
}

/// How a request to stop went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// It was asked to end.
    Asked,
    /// It did not end when asked, and has been made to.
    Forced,
}

/// Asks the process of this number to end, or with `force` makes it, which is only
/// done to one asked at least a few seconds ago that is still there. Only a process
/// Vyne started, that may be stopped, and is still the one started, is signalled.
pub fn stop(pid: u32, force: bool) -> Result<Stopped, String> {
    let at = Pid::from_raw(pid.try_into().map_err(|_| "that is not a process number")?)
        .ok_or("that is not a process number")?;
    // Read before the lock is taken: reading takes time.
    let started = ps(&["-p", &pid.to_string(), "-o", "lstart="])?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut state = state();
    let Some(position) = state
        .tracked
        .iter()
        .position(|entry| entry.tracked.pid == pid)
    else {
        return Err("Vyne did not start that process, or it has ended".to_owned());
    };
    let entry = &mut state.tracked[position];
    if let Stop::Never(why) = &entry.tracked.stop {
        return Err(why.clone());
    }
    if started.is_empty() {
        state.tracked.remove(position);
        return Err("it has already ended".to_owned());
    }
    match &entry.born {
        Some(born) if *born != started => {
            state.tracked.remove(position);
            return Err(
                "its number now belongs to another process, which is left alone".to_owned(),
            );
        }
        Some(_) => {}
        None => entry.born = Some(started),
    }
    let signal = |signal| {
        let sent = if entry.tracked.group {
            kill_process_group(at, signal)
        } else {
            kill_process(at, signal)
        };
        sent.map_err(|error| format!("cannot signal it: {error}"))
    };
    if !force {
        signal(Signal::TERM)?;
        if entry.tracked.group {
            // Only to wake those stopped. A group the TERM has already ended may refuse
            // it, as macOS does with EPERM once all that is left are zombies.
            let _ = signal(Signal::CONT);
        }
        entry.asked.get_or_insert_with(Instant::now);
        return Ok(Stopped::Asked);
    }
    match entry.asked.map(|asked| asked.elapsed()) {
        None => Err("it has not been asked to end yet: ask first".to_owned()),
        Some(since) if since < GRACE => Err("it was asked to end only a moment ago".to_owned()),
        Some(_) if test_kill_process(at).is_err() => Err("it has already ended".to_owned()),
        Some(_) => signal(Signal::KILL).map(|()| Stopped::Forced),
    }
}

// What Scheme calls. Numbers are formatted here, so that a table sorts them by value.

fn pid_of(number: isize) -> Result<u32, String> {
    u32::try_from(number).map_err(|_| "a process number is not negative".to_owned())
}

/// One row as text: number, name (indented under what started it), CPU use in percent
/// of one core, memory in MiB, GPU, kind, what started it, what it is for, whether it
/// may be stopped (yes or no), and what is lost if it is, or why not.
fn say(row: &Row) -> Vec<String> {
    let indent = match row.depth {
        0 => String::new(),
        depth => format!("{}└ ", "  ".repeat(depth - 1)),
    };
    let cpu = row.cpu_tenths.map_or("n/a".to_owned(), |tenths| {
        format!("{:.1}", f64::from(tenths) / 10.0)
    });
    let mem = row.rss_kib.map_or("n/a".to_owned(), |kib| {
        format!("{:.1}", kib as f64 / 1024.0)
    });
    vec![
        row.pid.to_string(),
        format!("{indent}{}", row.name),
        cpu,
        mem,
        "n/a".to_owned(),
        row.kind.clone(),
        row.started_by.clone(),
        row.why.clone(),
        if row.stoppable { "yes" } else { "no" }.to_owned(),
        row.note.clone(),
    ]
}

pub(crate) fn process_sample() -> Result<Vec<Vec<String>>, String> {
    Ok(sample()?.0.iter().map(say).collect())
}

/// CPU use in tenths of a percent of one core, memory in KiB, the number of cores and
/// of processes, of the latest sample.
pub(crate) fn process_totals() -> Vec<isize> {
    let totals = totals();
    let number = |value: u64| isize::try_from(value).unwrap_or(isize::MAX);
    vec![
        number(totals.cpu_tenths.into()),
        number(totals.rss_kib),
        number(totals.cores.into()),
        number(totals.count.into()),
    ]
}

pub(crate) fn process_stop_warning(pid: isize) -> Result<String, String> {
    warning(pid_of(pid)?)
}

pub(crate) fn process_stop(pid: isize, force: bool) -> Result<String, String> {
    let said = match stop(pid_of(pid)?, force)? {
        Stopped::Asked => "asked",
        Stopped::Forced => "forced",
    };
    Ok(said.to_owned())
}

pub(crate) fn process_gpu_note() -> String {
    GPU.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;

    const PS: &str = "\
    1     0  1000  0.0  0:01.50 Mon Dec  1 10:00:00 2026 /sbin/launchd
 4242     1 20480 12.5 1-02:03:04.5 Mon Dec  1 10:00:01 2026 /Applications/My App/helper
";

    #[test]
    fn what_ps_prints_is_read_with_spaces_in_the_program() {
        let read = parse(PS);
        assert_eq!(read.len(), 2);
        assert_eq!(read[1].pid, 4242);
        assert_eq!(read[1].parent, 1);
        assert_eq!(read[1].rss_kib, 20480);
        assert_eq!(read[1].name, "helper");
        assert_eq!(read[1].started, "Mon Dec 1 10:00:01 2026");
        assert_eq!(
            read[1].cpu_seconds,
            86_400.0 + 2.0 * 3600.0 + 3.0 * 60.0 + 4.5
        );
        assert_eq!(parse("garbage\n\n 5 x\n"), Vec::new());
    }

    #[test]
    fn a_process_started_here_is_listed_and_stopped_only_when_asked_first() {
        let mut child = Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = child.id();
        track(Tracked {
            pid,
            name: "sleep".into(),
            kind: "script process".into(),
            started_by: "a test".into(),
            why: "to be stopped".into(),
            group: true,
            stop: Stop::Allowed("nothing".into()),
        });
        let (rows, totals) = sample().unwrap();
        let row = rows
            .iter()
            .find(|row| row.pid == pid)
            .expect("it is listed");
        assert!(row.stoppable && row.rss_kib.is_some());
        assert!(totals.count >= 1 && totals.rss_kib > 0);
        // Not before it was asked, and not what was never started here.
        assert!(stop(pid, true).unwrap_err().contains("asked"));
        assert!(stop(std::process::id(), false).is_err());
        assert_eq!(warning(pid).unwrap(), "nothing");
        assert_eq!(stop(pid, false), Ok(Stopped::Asked));
        child.wait().unwrap();
        let (rows, _) = sample().unwrap();
        assert!(
            rows.iter().all(|row| row.pid != pid),
            "an ended process is dropped"
        );
    }

    #[test]
    fn a_process_that_may_never_be_stopped_is_refused_with_why() {
        track(Tracked {
            pid: std::process::id(),
            name: "vyne".into(),
            kind: "server".into(),
            started_by: "you".into(),
            why: "holds everything".into(),
            group: false,
            stop: Stop::Never("it is the editor itself".into()),
        });
        assert_eq!(
            stop(std::process::id(), false),
            Err("it is the editor itself".into())
        );
        forget(std::process::id());
    }

    #[test]
    fn a_grammar_build_is_listed_by_its_program_and_dropped_when_it_ends() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        grammar_build(pid, "/usr/bin/cc -O2 -fPIC -shared parser.c");
        let (rows, _) = sample().unwrap();
        let row = rows
            .iter()
            .find(|row| row.pid == pid)
            .expect("it is listed");
        assert_eq!(
            (row.name.as_str(), row.kind.as_str()),
            ("cc", "grammar build")
        );
        assert!(row.why.ends_with("parser.c") && row.stoppable);
        forget(pid);
        let _ = child.kill();
        let _ = child.wait();
    }
}
