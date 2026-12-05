//! Runs the programs scripts start, each in a process group of its own, and passes on
//! what they print no faster than the editor takes it. A program that prints faster
//! than that is left to wait at its full pipe.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};
use vyne_core::{Ansi, BufferId, Event, ProcessEnd, ProcessJob};

/// The most bytes read at once, and the most such parts held that wait to be passed
/// on.
const READ: usize = 64 * 1024;
const HELD: usize = 4;
/// The most pieces of input held for a program that has not taken them.
const WAITING: usize = 64;
/// The most bytes passed on at once, within what is read at once.
const PASSED: usize = 256 * 1024;
/// The least time between one part passed on and the next, so that the editor has
/// time for its users.
const PAUSE: Duration = Duration::from_millis(30);
/// How long a process asked to end has before it is made to.
const PATIENCE: Duration = Duration::from_secs(1);
/// How often a quiet process is looked at.
const LOOK: Duration = Duration::from_millis(50);

/// Takes what is said of a process, and drops or answers the sender once it has been
/// dealt with, until when no more is said.
pub(crate) type Hear = Arc<dyn Fn(Event, SyncSender<()>) + Send + Sync>;

/// How far the end of a process has come.
#[derive(Default)]
struct Life {
    /// It has been waited for, so that its group's number may be another's.
    over: bool,
    /// When it was asked to end, and whether it has since been made to.
    asked: Option<Instant>,
    forced: bool,
}

#[derive(Clone)]
struct Group {
    id: Pid,
    life: Arc<Mutex<Life>>,
}

impl Group {
    fn life(&self) -> MutexGuard<'_, Life> {
        self.life.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sends a signal to every process of the group, unless it is over.
    fn signal(&self, signal: Signal) {
        let life = self.life();
        if !life.over {
            // One with nothing left in it cannot be signalled, which does no harm.
            let _ = kill_process_group(self.id, signal);
        }
    }

    /// Asks it to end, and wakes it if it is stopped so that it hears.
    fn ask_to_end(&self) {
        self.life().asked.get_or_insert_with(Instant::now);
        self.signal(Signal::TERM);
        self.signal(Signal::CONT);
    }

    /// Ends one that has not ended when asked to. Returns whether it has been long
    /// enough since to stop waiting for what is still written for it.
    fn insist(&self) -> bool {
        let (asked, forced) = {
            let life = self.life();
            (life.asked, life.forced)
        };
        let Some(since) = asked.map(|asked| asked.elapsed()) else {
            return false;
        };
        if since >= PATIENCE && !forced {
            self.signal(Signal::KILL);
            self.life().forced = true;
        }
        since >= PATIENCE * 3
    }
}

pub(crate) struct Processes {
    hear: Hear,
    /// The group of each buffer's process.
    running: BTreeMap<BufferId, Group>,
    /// What those started to read input are yet to be given, and their numbers.
    inputs: BTreeMap<BufferId, (u64, SyncSender<Vec<u8>>)>,
    /// Those replaced or given up, which may not have ended yet.
    leaving: Vec<Group>,
}

impl Processes {
    pub(crate) fn new(hear: Hear) -> Self {
        Self {
            hear,
            running: BTreeMap::new(),
            leaving: Vec::new(),
            inputs: BTreeMap::new(),
        }
    }

    /// Does what the editor asks. Returns what is to be told it at once.
    pub(crate) fn job(&mut self, job: ProcessJob) -> Option<Event> {
        self.leaving.retain(|group| !group.life().over);
        match job {
            ProcessJob::Start {
                buffer,
                label,
                process,
                command,
                directory,
                input,
            } => {
                self.closed(buffer);
                let hear = self.hear.clone();
                match start(&command, &directory, input, (buffer, &label), process, hear) {
                    Ok((group, writer)) => {
                        self.running.insert(buffer, group);
                        if let Some(writer) = writer {
                            self.inputs.insert(buffer, (process, writer));
                        }
                        None
                    }
                    Err(error) => {
                        let program = command.first().map_or("", String::as_str);
                        let directory = directory.display();
                        let why = format!("cannot run {program} in {directory}: {error}");
                        Some(Event::ProcessEnded {
                            buffer,
                            process,
                            end: ProcessEnd::Failed(why),
                        })
                    }
                }
            }
            ProcessJob::Write { buffer, text } => {
                let (process, writer) = self.inputs.get(&buffer)?;
                // This thread is not to wait for a program that is not reading.
                match writer.try_send(text.into_bytes()) {
                    Err(TrySendError::Full(_)) => Some(Event::ProcessOutput {
                        buffer,
                        process: *process,
                        printed: Ansi::default()
                            .read("Input was dropped: the program is not reading it\n"),
                    }),
                    _ => None,
                }
            }
            ProcessJob::EndInput { buffer } => {
                // The writer ends the input once it has written what it holds.
                self.inputs.remove(&buffer);
                None
            }
            ProcessJob::Signal { buffer, name } => {
                let signal = match name.as_str() {
                    "INT" => Signal::INT,
                    "TERM" => Signal::TERM,
                    "KILL" => Signal::KILL,
                    "HUP" => Signal::HUP,
                    "QUIT" => Signal::QUIT,
                    "STOP" => Signal::STOP,
                    "CONT" => Signal::CONT,
                    "USR1" => Signal::USR1,
                    "USR2" => Signal::USR2,
                    _ => return None,
                };
                if let Some(group) = self.running.get(&buffer) {
                    group.signal(signal);
                }
                None
            }
            ProcessJob::Kill { buffer } => {
                if let Some(group) = self.running.get(&buffer) {
                    group.ask_to_end();
                }
                None
            }
        }
    }

    /// Ends the process of a buffer that is no longer there to be written to.
    pub(crate) fn closed(&mut self, buffer: BufferId) {
        self.inputs.remove(&buffer);
        if let Some(group) = self.running.remove(&buffer) {
            group.ask_to_end();
            self.leaving.push(group);
        }
    }
}

impl Drop for Processes {
    /// Nothing outlives the server: there is no one left to ask politely for.
    fn drop(&mut self) {
        for group in self.running.values().chain(&self.leaving) {
            group.signal(Signal::KILL);
        }
    }
}

/// Starts a program, and the threads that read what it prints and pass it on.
fn start(
    command: &[String],
    directory: &Path,
    reads: bool,
    (buffer, label): (BufferId, &str),
    process: u64,
    hear: Hear,
) -> io::Result<(Group, Option<SyncSender<Vec<u8>>>)> {
    let none = || io::Error::other("it has no command");
    let (program, _) = command.split_first().ok_or_else(none)?;
    // One pipe for both, so that what it prints stays in order.
    let (mut output, input) = io::pipe()?;
    let (parts, read) = mpsc::sync_channel::<Vec<u8>>(HELD);
    thread::Builder::new()
        .name("vyne-process-read".to_owned())
        .spawn(move || {
            let mut part = vec![0; READ];
            loop {
                match output.read(&mut part) {
                    Ok(0) => break,
                    Ok(length) => {
                        if parts.send(part[..length].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        })?;
    // In a directory of another machine, it runs there (M23). Its input is then held
    // open even if it reads none: that it ends is how the other side hears to stop.
    let remote = vyne_core::remote::Name::of(directory);
    let there = remote
        .as_ref()
        .map(|name| vyne_core::remote::process(name, command, reads))
        .transpose()
        .map_err(io::Error::other)?;
    let (runs, at) = match &there {
        Some(argv) => (argv.as_slice(), std::env::temp_dir()),
        None => (command, directory.to_path_buf()),
    };
    let Some((first, rest)) = runs.split_first() else {
        return Err(io::Error::other("there is no command"));
    };
    // The command, and with it this end of the pipe, goes at the end of this line.
    let stdin = match reads || remote.is_some() {
        true => Stdio::piped(),
        false => Stdio::null(),
    };
    let mut child = Command::new(first)
        .args(rest)
        .current_dir(at)
        .stdin(stdin)
        .stdout(input.try_clone()?)
        .stderr(input)
        .process_group(0)
        .spawn()?;
    let mut theirs_to_read = child.stdin.take();
    let held = (!reads).then(|| theirs_to_read.take()).flatten();
    // Listed in the process monitor until it has been waited for.
    vyne_script::monitor::track(vyne_script::monitor::Tracked {
        pid: child.id(),
        name: program.clone(),
        kind: "script process".to_owned(),
        started_by: format!("a script, writing into {label}"),
        why: command.join(" "),
        group: true,
        stop: vyne_script::monitor::Stop::Allowed(format!(
            "Its output in {label} stops, and what it was running is left unfinished."
        )),
    });
    let group = Group {
        id: Pid::from_child(&child),
        life: Arc::default(),
    };
    let theirs = group.clone();
    thread::Builder::new()
        .name("vyne-process".to_owned())
        .spawn(move || {
            pass_on(child, &read, &theirs, buffer, process, &hear);
            drop(held);
        })
        .inspect_err(|_| group.signal(Signal::KILL))?;
    let writer = theirs_to_read
        .map(write_to)
        .transpose()
        .inspect_err(|_| group.signal(Signal::KILL))?;
    Ok((group, writer))
}

/// Writes what is sent to a program's input, on a thread of its own, as one that is
/// printing rather than reading fills the pipe. The input ends when no more can be
/// sent, or the program no longer takes it.
fn write_to(mut stdin: ChildStdin) -> io::Result<SyncSender<Vec<u8>>> {
    let (writer, parts) = mpsc::sync_channel::<Vec<u8>>(WAITING);
    thread::Builder::new()
        .name("vyne-process-write".to_owned())
        .spawn(move || {
            for part in parts {
                if stdin.write_all(&part).is_err() {
                    break;
                }
            }
        })?;
    Ok(writer)
}

/// Passes on what a process prints, and then how it ended.
fn pass_on(
    child: Child,
    read: &Receiver<Vec<u8>>,
    group: &Group,
    buffer: BufferId,
    process: u64,
    hear: &Hear,
) {
    let say = |event| {
        let (taken, wait) = mpsc::sync_channel(1);
        hear(event, taken);
        // Dropped too if the server is stopping.
        let _ = wait.recv();
    };
    let mut ansi = Ansi::default();
    let mut cut = Vec::new();
    loop {
        match read.recv_timeout(LOOK) {
            Ok(mut bytes) => {
                while bytes.len() + READ <= PASSED {
                    let Ok(more) = read.try_recv() else { break };
                    bytes.extend(more);
                }
                let printed = ansi.read(&decode(&mut cut, &bytes));
                if !printed.text.is_empty() || printed.rewind {
                    say(Event::ProcessOutput {
                        buffer,
                        process,
                        printed,
                    });
                    thread::sleep(PAUSE);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Something outside the group may hold the pipe of one that was ended.
        if group.insist() {
            break;
        }
    }
    let pid = child.id();
    let end = wait_for(child, group);
    vyne_script::monitor::forget(pid);
    say(Event::ProcessEnded {
        buffer,
        process,
        end,
    });
}

/// Waits for a process, without keeping others from signalling it meanwhile.
fn wait_for(mut child: Child, group: &Group) -> ProcessEnd {
    loop {
        let waited = {
            let mut life = group.life();
            let waited = child.try_wait();
            life.over = !matches!(waited, Ok(None));
            waited
        };
        match waited {
            Ok(Some(status)) => return ended(status),
            Ok(None) => {}
            Err(error) => return ProcessEnd::Failed(error.to_string()),
        }
        group.insist();
        thread::sleep(LOOK);
    }
}

fn ended(status: ExitStatus) -> ProcessEnd {
    match (status.code(), status.signal()) {
        (Some(code), _) => ProcessEnd::Exited(code),
        (None, Some(signal)) => ProcessEnd::Signalled(signal),
        (None, None) => ProcessEnd::Failed("it ended in no known way".to_owned()),
    }
}

/// The text of more bytes, after those of a character cut off before, keeping back
/// the start of one cut off now.
fn decode(cut: &mut Vec<u8>, bytes: &[u8]) -> String {
    cut.extend_from_slice(bytes);
    let mut text = String::new();
    let mut rest = cut.as_slice();
    loop {
        let error = match std::str::from_utf8(rest) {
            Ok(valid) => {
                text.push_str(valid);
                rest = &[];
                break;
            }
            Err(error) => error,
        };
        let (valid, after) = rest.split_at(error.valid_up_to());
        text.push_str(&String::from_utf8_lossy(valid));
        let Some(wrong) = error.error_len() else {
            rest = after;
            break;
        };
        text.push(char::REPLACEMENT_CHARACTER);
        rest = &after[wrong..];
    }
    let kept = rest.len();
    cut.drain(..cut.len() - kept);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_cut_in_two_is_read_whole() {
        let mut cut = Vec::new();
        let bytes = "aé€".as_bytes();
        let read: String = bytes.iter().map(|&one| decode(&mut cut, &[one])).collect();
        assert_eq!(read, "aé€");
        assert_eq!(decode(&mut cut, b"\xffb\xc3"), "\u{fffd}b");
        assert_eq!(decode(&mut cut, b"\xa9"), "é");
    }
}
