//! One agent's host (M51). `vyne agent-host <run-dir>` starts one agent on a PTY of its own,
//! in a session of its own, so that killing any Vyne process, even with `kill -9`, leaves the
//! agent running. The engine finds it again through the run directory:
//!
//! | File | Written by | Holds |
//! |---|---|---|
//! | `run.json` | the engine, before the host starts | [`Run`]: the program, its arguments, directory and environment |
//! | `host.pid` | the host, first | [`Proc`]: the host's pid and start time |
//! | `agent.pid` | the host, once the agent runs | [`Proc`]: the agent's pid (its process group) and start time |
//! | `host.sock` | the host | the socket that [`Client`] speaks to: one line of JSON per message |
//! | `output.log` | the host | all the agent printed, capped at 8 MiB and rotated once to `output.1.log` |
//! | `exit.json` | the host, when the agent ends | [`Exit`] |
//! | `host.err` | the host, if it could not start the agent | why, as text |
//! | `agent.note` | the host | why OpenCode's live state is not known, as text |
//!
//! Every JSON file is written whole, to a temporary name and then renamed, so a reader never
//! sees half of one. After the agent ends the host keeps its socket for a minute, so an engine
//! can collect the result, and then quits.
//!
//! The host forks by running itself again, as `unsafe` is forbidden here: `agent-host <dir>`
//! starts `agent-host --detached <dir>` and exits at once, and the detached one calls `setsid`.
//! Its parent is gone, so it belongs to no Vyne process, group or terminal.

use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rustix::fs::{Mode, OFlags};
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::{Pid, Signal, kill_process_group, setsid, test_kill_process};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

mod opencode;
pub use opencode::{CONFIG as OPENCODE_CONFIG, NOTE, is_opencode, merged, tools as opencode_tools};

/// The subcommand of `vyne` that is the host.
pub const SUBCOMMAND: &str = "agent-host";
/// The first word of a terminal's command that attaches to a run's host instead of starting
/// a program (M55): `[ATTACH, <run dir>]`.
pub const ATTACH: &str = "@agent-run";
pub const RUN: &str = "run.json";
pub const HOST_PID: &str = "host.pid";
pub const AGENT_PID: &str = "agent.pid";
pub const SOCKET: &str = "host.sock";
pub const EXIT: &str = "exit.json";
pub const LOG: &str = "output.log";
pub const OLD_LOG: &str = "output.1.log";
pub const FAILED: &str = "host.err";

/// The most `output.log` holds before it is rotated.
pub const LOG_CAP: u64 = 8 << 20;
/// What the host keeps in memory for whoever attaches.
pub const RING: usize = 256 << 10;
/// How long the host waits after the agent ends, so an engine can collect the result.
pub const LINGER: Duration = Duration::from_secs(60);
/// The version of the protocol, which `Hello` gives.
pub const VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("the host sent what is not understood: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the host says: {0}")]
    Host(String),
    #[error("the host closed the connection")]
    Closed,
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the engine asks the host to run: `run.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub cwd: PathBuf,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "cols")]
    pub cols: u16,
    #[serde(default = "rows")]
    pub rows: u16,
    /// How the host is to tell the board what an agent does that runs no hooks itself
    /// (OpenCode): the words after `vyne hook EVENT opencode`. Empty for any other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hook: Vec<String>,
}

fn cols() -> u16 {
    120
}

fn rows() -> u16 {
    40
}

/// A process and when it started, so that a pid used again by another process is not taken
/// for it: `host.pid` and `agent.pid`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proc {
    pub pid: u32,
    /// As `ps -o lstart` gives it; `None` where it could not be read.
    pub started: Option<String>,
}

impl Proc {
    pub fn of(pid: u32) -> Self {
        Self {
            pid,
            started: started(pid),
        }
    }

    fn rustix(&self) -> Option<Pid> {
        i32::try_from(self.pid).ok().and_then(Pid::from_raw)
    }

    /// Whether this process still runs: the pid is alive and started when it did.
    pub fn alive(&self) -> bool {
        self.rustix()
            .is_some_and(|pid| test_kill_process(pid).is_ok())
            && (self.started.is_none() || started(self.pid) == self.started)
    }

    /// Kills the process's group: the agent and whatever it started.
    pub fn kill_group(&self) {
        if let Some(pid) = self.rustix() {
            let _ = kill_process_group(pid, Signal::KILL);
        }
    }
}

/// How the agent ended: `exit.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exit {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub at_ms: u64,
}

/// What a client asks the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Hello,
    /// Answers `Ok`, then sends what the host holds in memory and everything the agent
    /// prints, as `Output`, between the replies to whatever else is asked.
    Attach,
    /// Typing, in base64.
    Input {
        data: String,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    Tail {
        lines: usize,
    },
    Status,
    /// `TERM`, `INT`, `HUP`, `KILL`, `QUIT`, `STOP` or `CONT`, to the agent's process group.
    Signal {
        signal: String,
    },
    /// Stops the `Output` that `Attach` started.
    Detach,
}

/// What the host answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Hello {
        version: u32,
        host_pid: u32,
        agent_pid: u32,
    },
    Ok,
    /// What the agent printed, in base64.
    Output {
        data: String,
    },
    Tail {
        text: String,
    },
    Status {
        running: bool,
        agent_pid: u32,
        exit: Option<Exit>,
        /// When the agent last printed anything, in ms since the epoch.
        #[serde(default)]
        last_output_ms: Option<u64>,
    },
    Error {
        message: String,
    },
}

/// Writes `value` as JSON to `path` whole: to a temporary name, then renamed.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(
        &temporary,
        serde_json::to_vec(value).map_err(io::Error::other)?,
    )?;
    fs::rename(&temporary, path)
}

/// Reads a JSON file of the run directory; `None` if it is missing or not understood.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// When a process started, as `ps` gives it: the same on macOS and Linux, and it needs no
/// `unsafe`. `None` if it is not running.
pub fn started(pid: u32) -> Option<String> {
    let out = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .env("LC_ALL", "C")
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}

/// Starts a host for the run in `dir`, whose `run.json` must be written. Returns once the
/// host has detached; from then on it runs whatever happens to the caller.
pub fn spawn(vyne: &Path, dir: &Path) -> io::Result<()> {
    let status = in_own_scope(vyne)
        .arg(SUBCOMMAND)
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "the agent host did not start ({status})"
        )))
    }
}

/// On Linux a desktop may run Vyne in a systemd scope that is stopped when the app quits, and
/// `setsid` does not leave it. There the host goes in a scope of its own.
#[cfg(target_os = "linux")]
fn in_own_scope(vyne: &Path) -> Command {
    let in_app_scope = fs::read_to_string("/proc/self/cgroup").is_ok_and(|groups| {
        groups
            .lines()
            .any(|line| line.contains("/app-") && line.ends_with(".scope"))
    });
    let has_systemd_run = || {
        Command::new("systemd-run")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    if in_app_scope && has_systemd_run() {
        let mut command = Command::new("systemd-run");
        command
            .args(["--user", "--scope", "--quiet", "--collect"])
            .arg(vyne);
        command
    } else {
        Command::new(vyne)
    }
}

#[cfg(not(target_os = "linux"))]
fn in_own_scope(vyne: &Path) -> Command {
    Command::new(vyne)
}

/// The host's entry point: what `vyne` does with `args` (its whole argument list, the program
/// first) if they ask for the host. `helper` is the argument that makes `vyne` start a
/// program on the terminal that is its input. Returns the exit code, or `None` if `args` are
/// not the host's.
pub fn main(args: &[String], helper: &str) -> Option<i32> {
    let [_, word, rest @ ..] = args else {
        return None;
    };
    if word != SUBCOMMAND {
        return None;
    }
    let code = match rest {
        [dir] => detach(Path::new(dir)),
        [flag, dir] if flag == "--detached" => {
            let dir = Path::new(dir);
            match serve(dir, helper) {
                Ok(()) => 0,
                Err(error) => {
                    let _ = fs::write(dir.join(FAILED), error.to_string());
                    1
                }
            }
        }
        _ => {
            eprintln!("usage: vyne {SUBCOMMAND} <run-dir>");
            2
        }
    };
    Some(code)
}

/// The first fork: starts the detached host and ends, so the host's parent is gone.
fn detach(dir: &Path) -> i32 {
    let started = std::env::current_exe().and_then(|me| {
        Command::new(me)
            .args([SUBCOMMAND, "--detached"])
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    });
    match started {
        Ok(_) => 0,
        Err(error) => {
            let _ = fs::write(dir.join(FAILED), error.to_string());
            1
        }
    }
}

/// What the threads of a host share.
struct Shared {
    ring: VecDeque<u8>,
    /// Attached clients, each with a channel that drops it when full, so one slow client
    /// never holds the agent up.
    clients: Vec<(u64, SyncSender<Vec<u8>>)>,
    next_client: u64,
    exit: Option<Exit>,
    output_ms: Option<u64>,
}

fn locked(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The detached host: its own session, the agent on a PTY, the log and the socket.
fn serve(dir: &Path, helper: &str) -> io::Result<()> {
    setsid()?;
    write_json(&dir.join(HOST_PID), &Proc::of(std::process::id()))?;
    let mut run: Run = read_json(&dir.join(RUN))
        .ok_or_else(|| io::Error::other(format!("there is no readable {RUN}")))?;
    let inherited = std::env::var(opencode::CONFIG).ok();
    let ready = opencode::prepare(&mut run, inherited.as_deref());
    if let Some(note) = &ready.note {
        let _ = fs::write(dir.join(NOTE), note);
    }

    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    fcntl_setfd(&master, FdFlags::CLOEXEC)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let name = ptsname(&master, Vec::new())?;
    let slave: OwnedFd = rustix::fs::open(
        name.to_str().map_err(io::Error::other)?,
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    tcsetwinsize(&slave, size(run.cols, run.rows))?;
    let mut child = {
        // The command holds the slave's descriptors: it goes once the agent is started, so
        // the agent holds the slave's last ones and the master sees it end.
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg(helper)
            .arg(&run.program)
            .args(&run.args)
            .current_dir(&run.cwd)
            .envs(&run.env)
            .envs(ready.env)
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env("TERM_PROGRAM", "vyne")
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        command.spawn()?
    };
    let agent_pid = child.id();
    write_json(&dir.join(AGENT_PID), &Proc::of(agent_pid))?;

    let socket = dir.join(SOCKET);
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o700))?;

    let shared = Arc::new(Mutex::new(Shared {
        ring: VecDeque::new(),
        clients: Vec::new(),
        next_client: 0,
        exit: None,
        output_ms: None,
    }));
    let master = Arc::new(master);
    let (typed, typing) = mpsc::channel::<Vec<u8>>();
    let mut writer = File::from(rustix::io::dup(&*master)?);
    thread::spawn(move || {
        for part in typing {
            if writer.write_all(&part).is_err() {
                break;
            }
        }
    });
    let reader = File::from(rustix::io::dup(&*master)?);
    let (theirs, logs) = (shared.clone(), dir.to_owned());
    thread::spawn(move || read_output(reader, &logs, &theirs));
    if let Some(server) = ready.server {
        let (theirs, dir) = (shared.clone(), dir.to_owned());
        let gone = move || locked(&theirs).exit.is_some();
        thread::spawn(move || opencode::follow(server, &run, &dir, &gone));
    }
    let (theirs, exits) = (shared.clone(), dir.join(EXIT));
    thread::spawn(move || {
        let status = child.wait();
        let exit = Exit {
            code: status.as_ref().ok().and_then(|status| status.code()),
            signal: status.as_ref().ok().and_then(|status| status.signal()),
            at_ms: now_ms(),
        };
        let _ = write_json(&exits, &exit);
        locked(&theirs).exit = Some(exit);
        thread::sleep(LINGER);
        std::process::exit(0);
    });

    let host_pid = std::process::id();
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let (shared, typed, master) = (shared.clone(), typed.clone(), master.clone());
        thread::spawn(move || {
            let _ = answer(stream, &shared, &typed, &master, (host_pid, agent_pid));
        });
    }
    Ok(())
}

fn size(cols: u16, rows: u16) -> Winsize {
    Winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// Reads what the agent prints into the log, the ring and every attached client.
fn read_output(mut reader: File, dir: &Path, shared: &Mutex<Shared>) {
    let mut log = Log::open(dir);
    let mut buffer = vec![0u8; 16 << 10];
    loop {
        let read = match reader.read(&mut buffer) {
            // Every process on the terminal is gone (EIO on Linux).
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        let part = &buffer[..read];
        log.append(part);
        let mut shared = locked(shared);
        shared.ring.extend(part);
        shared.output_ms = Some(now_ms());
        let over = shared.ring.len().saturating_sub(RING);
        shared.ring.drain(..over);
        // A full channel drops its client rather than wait for it.
        shared
            .clients
            .retain(|(_, client)| client.try_send(part.to_vec()).is_ok());
    }
}

/// `output.log`, rotated once at [`LOG_CAP`].
struct Log {
    dir: PathBuf,
    file: Option<File>,
    size: u64,
}

impl Log {
    fn open(dir: &Path) -> Self {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(LOG))
            .ok();
        let size = file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .map_or(0, |meta| meta.len());
        Self {
            dir: dir.to_owned(),
            file,
            size,
        }
    }

    fn append(&mut self, part: &[u8]) {
        if self.size + part.len() as u64 > LOG_CAP {
            let _ = fs::rename(self.dir.join(LOG), self.dir.join(OLD_LOG));
            *self = Self::open(&self.dir);
        }
        if let Some(file) = &mut self.file
            && file.write_all(part).is_ok()
        {
            self.size += part.len() as u64;
        }
    }
}

/// Answers one client until it goes.
fn answer(
    stream: UnixStream,
    shared: &Arc<Mutex<Shared>>,
    typed: &mpsc::Sender<Vec<u8>>,
    master: &OwnedFd,
    (host_pid, agent_pid): (u32, u32),
) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let writer = Arc::new(Mutex::new(stream.try_clone()?));
    let mut attached: Option<u64> = None;
    for line in BufReader::new(stream).lines() {
        let request = match serde_json::from_str::<Request>(&line?) {
            Ok(request) => request,
            Err(error) => {
                send(
                    &writer,
                    &Reply::Error {
                        message: error.to_string(),
                    },
                )?;
                continue;
            }
        };
        let reply = match request {
            Request::Hello => Reply::Hello {
                version: VERSION,
                host_pid,
                agent_pid,
            },
            Request::Status => {
                let (exit, last_output_ms) = {
                    let shared = locked(shared);
                    (shared.exit.clone(), shared.output_ms)
                };
                Reply::Status {
                    running: exit.is_none(),
                    agent_pid,
                    exit,
                    last_output_ms,
                }
            }
            Request::Tail { lines } => Reply::Tail {
                text: tail(&locked(shared).ring, lines),
            },
            Request::Input { data } => match STANDARD.decode(data) {
                Ok(bytes) => {
                    let _ = typed.send(bytes);
                    Reply::Ok
                }
                Err(error) => failed(error),
            },
            Request::Resize { cols, rows } => match tcsetwinsize(master, size(cols, rows)) {
                Ok(()) => Reply::Ok,
                Err(error) => failed(error),
            },
            Request::Signal { signal } => match signal_named(&signal) {
                Some(signal) => {
                    Proc {
                        pid: agent_pid,
                        started: None,
                    }
                    .rustix()
                    .map(|pid| kill_process_group(pid, signal));
                    Reply::Ok
                }
                None => Reply::Error {
                    message: format!("there is no signal {signal}"),
                },
            },
            Request::Attach if attached.is_none() => {
                // `Ok` first, so the reply to `Attach` comes before any `Output`.
                send(&writer, &Reply::Ok)?;
                let (client, output) = mpsc::sync_channel::<Vec<u8>>(256);
                {
                    let mut shared = locked(shared);
                    let id = shared.next_client;
                    shared.next_client += 1;
                    // What is held first, then what comes, with nothing missed between.
                    let held: Vec<u8> = shared.ring.iter().copied().collect();
                    let _ = client.try_send(held);
                    shared.clients.push((id, client));
                    attached = Some(id);
                }
                let writer = writer.clone();
                thread::spawn(move || {
                    for part in output {
                        let data = STANDARD.encode(part);
                        if send(&writer, &Reply::Output { data }).is_err() {
                            break;
                        }
                    }
                });
                continue;
            }
            Request::Attach => Reply::Ok,
            Request::Detach => {
                if let Some(id) = attached.take() {
                    locked(shared).clients.retain(|(client, _)| *client != id);
                }
                Reply::Ok
            }
        };
        send(&writer, &reply)?;
    }
    if let Some(id) = attached {
        locked(shared).clients.retain(|(client, _)| *client != id);
    }
    Ok(())
}

fn failed(error: impl ToString) -> Reply {
    Reply::Error {
        message: error.to_string(),
    }
}

fn send(writer: &Mutex<UnixStream>, reply: &Reply) -> io::Result<()> {
    let mut line = serde_json::to_vec(reply).map_err(io::Error::other)?;
    line.push(b'\n');
    writer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .write_all(&line)
}

fn signal_named(name: &str) -> Option<Signal> {
    Some(match name.trim_start_matches("SIG") {
        "TERM" => Signal::TERM,
        "INT" => Signal::INT,
        "HUP" => Signal::HUP,
        "KILL" => Signal::KILL,
        "QUIT" => Signal::QUIT,
        "STOP" => Signal::STOP,
        "CONT" => Signal::CONT,
        _ => return None,
    })
}

/// The last `lines` lines of what is held, as text.
fn tail(ring: &VecDeque<u8>, lines: usize) -> String {
    let bytes: Vec<u8> = ring.iter().copied().collect();
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// A connection to a host.
pub struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    /// Connects to the host of the run in `dir`. Fails if no host listens there.
    pub fn connect(dir: &Path) -> Result<Self> {
        let stream = UnixStream::connect(dir.join(SOCKET))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        Ok(Self {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
        })
    }

    /// Sends a request and reads the reply. An `Error` reply is an error.
    pub fn ask(&mut self, request: &Request) -> Result<Reply> {
        let mut line = serde_json::to_vec(request)?;
        line.push(b'\n');
        self.writer.write_all(&line)?;
        loop {
            match self.receive()? {
                // Streamed after `Attach`: not the reply. Read it with `receive` instead.
                Reply::Output { .. } => {}
                Reply::Error { message } => return Err(Error::Host(message)),
                reply => return Ok(reply),
            }
        }
    }

    /// The next message from the host: after `Attach`, the `Output` it streams.
    pub fn receive(&mut self) -> Result<Reply> {
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(Error::Closed);
        }
        Ok(serde_json::from_str(&line)?)
    }

    /// Whether the agent runs, and how it ended if it did.
    /// Whether the agent runs, its exit if it ended, and when it last printed.
    pub fn status(&mut self) -> Result<(bool, Option<Exit>, Option<u64>)> {
        match self.ask(&Request::Status)? {
            Reply::Status {
                running,
                exit,
                last_output_ms,
                ..
            } => Ok((running, exit, last_output_ms)),
            other => Err(Error::Host(format!("unexpected {other:?}"))),
        }
    }

    pub fn tail(&mut self, lines: usize) -> Result<String> {
        match self.ask(&Request::Tail { lines })? {
            Reply::Tail { text } => Ok(text),
            other => Err(Error::Host(format!("unexpected {other:?}"))),
        }
    }

    pub fn input(&mut self, bytes: &[u8]) -> Result<()> {
        self.ask(&Request::Input {
            data: STANDARD.encode(bytes),
        })
        .map(drop)
    }

    /// Starts the `Output` stream: read it with [`Client::receive`].
    pub fn attach(&mut self) -> Result<()> {
        self.ask(&Request::Attach).map(drop)
    }

    pub fn signal(&mut self, signal: &str) -> Result<()> {
        self.ask(&Request::Signal {
            signal: signal.to_owned(),
        })
        .map(drop)
    }
}

/// Bytes as an `Input` request's data.
pub fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// The bytes of an `Output` reply's data.
pub fn decode(data: &str) -> Vec<u8> {
    STANDARD.decode(data).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_protocol_is_one_tagged_line_per_message() {
        let line = serde_json::to_string(&Request::Tail { lines: 3 }).unwrap();
        assert_eq!(line, r#"{"type":"tail","lines":3}"#);
        let reply: Reply = serde_json::from_str(r#"{"type":"ok"}"#).unwrap();
        assert_eq!(reply, Reply::Ok);
    }

    #[test]
    fn tail_gives_the_last_lines() {
        let ring: VecDeque<u8> = b"one\ntwo\nthree\n".iter().copied().collect();
        assert_eq!(tail(&ring, 2), "two\nthree");
        assert_eq!(tail(&ring, 9), "one\ntwo\nthree");
    }

    #[test]
    fn the_log_rotates_once_at_its_cap() {
        let dir = std::env::temp_dir().join(format!("vbh-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut log = Log::open(&dir);
        log.size = LOG_CAP - 2;
        log.append(b"abc");
        assert!(dir.join(OLD_LOG).exists());
        assert_eq!(fs::read(dir.join(LOG)).unwrap(), b"abc");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn this_process_is_alive_and_another_start_time_is_not() {
        let me = Proc::of(std::process::id());
        assert!(me.started.is_some());
        assert!(me.alive());
        let recycled = Proc {
            started: Some("Thu Jan  1 00:00:00 1970".to_owned()),
            ..me
        };
        assert!(!recycled.alive());
    }
}
