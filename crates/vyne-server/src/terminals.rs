//! Runs the programs of embedded terminals, each on a pseudoterminal, and keeps the
//! screen their output makes: see `docs/decisions/0030-embedded-terminal.md`.
//!
//! Reading and drawing are apart. A thread per terminal reads what the program prints,
//! as fast as the emulator takes it, and tells the editor that the screen changed at
//! most once until a view is made from it; what the editor shows is the screen as it
//! then is. A program that floods therefore never fills the editor's queue, and typing
//! goes to the program at once, on a thread of its own.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use rustix::fs::{Mode, OFlags};
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::{Pid, Signal, ioctl_tiocsctty, kill_process_group, setsid};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};
use vyne_core::terminal::copy::{CopyMode, Pos, View};
use vyne_core::terminal::{
    Emulator, KeyEvent, Modes, MouseMode, MouseMove, PortWatcher, Screen, encode_key_event,
    encode_paste,
};
use vyne_core::{BufferId, CopyStep, Event, ProcessEnd, TerminalJob};

/// The word that makes a binary the helper that starts a terminal's program.
pub const HELPER: &str = "__pty-exec";
/// The most bytes read at once.
const READ: usize = 64 * 1024;
/// The least time between one change told of and the next that may be looked at.
const PAUSE: Duration = Duration::from_millis(16);
/// The most pieces of input held for a program that has not taken them.
const WAITING: usize = 256;
/// How long a program asked to end has before it is made to.
const PATIENCE: Duration = Duration::from_secs(1);

/// What the editor is told by a terminal, off its own threads.
pub(crate) type Notify = Arc<dyn Fn(Event) + Send + Sync>;

/// What a terminal's thread and the server both hold.
struct Shared {
    /// The screen as the emulator, which its thread owns, last left it, without its
    /// scrollback, and how many rows of that there are.
    screen: Screen,
    history: usize,
    /// A size the emulator is yet to be made.
    resize: Option<(usize, usize)>,
    /// Scrolls of the view the emulator is yet to make, in order.
    scrolls: Vec<isize>,
    /// What copy mode is yet to be made to do, in order.
    copy_steps: Vec<CopyStep>,
    /// Jumps to a shell prompt the emulator is yet to make: forward or back.
    prompt_jumps: Vec<bool>,
    /// Where copy mode is, while it is on.
    copy: Option<View>,
}

/// The emulator a terminal uses: Ghostty's where built with it, else the built-in one.
fn emulator(cols: usize, rows: usize) -> Box<dyn Emulator> {
    #[cfg(feature = "ghostty")]
    if let Ok(ghostty) = crate::ghostty::Ghostty::new(cols, rows) {
        return Box::new(ghostty);
    }
    Box::new(vyne_core::terminal::Basic::new(cols, rows))
}

pub(crate) struct Terminal {
    shared: Arc<Mutex<Shared>>,
    /// Whether the editor has been told of a change since it last looked.
    told: Arc<AtomicBool>,
    backend: Backend,
    input: SyncSender<Vec<u8>>,
    over: Arc<AtomicBool>,
    /// The keys the program was sent that have not come up.
    held: Vec<vyne_core::KeyCode>,
}

/// A screen as the editor sees it at one moment.
#[derive(Clone)]
pub(crate) struct Snapshot {
    pub screen: Screen,
    pub history: usize,
    /// Where the copy cursor and the mark are, in copy mode.
    pub copy: Option<View>,
}

pub(crate) struct Terminals {
    notify: Notify,
    running: BTreeMap<BufferId, Terminal>,
}

/// What a terminal's program runs on.
enum Backend {
    /// A pseudoterminal of this process, its program the leader of `group`.
    Pty { master: OwnedFd, group: Pid },
    /// An agent's host (M55), which outlives the terminal: closing the buffer only detaches.
    #[cfg(feature = "board")]
    Host {
        socket: Arc<Mutex<std::os::unix::net::UnixStream>>,
        /// While it is open it owns the agent's size, which a peek follows (M58).
        size: crate::peek::Owner,
    },
}

fn locked(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Terminals {
    pub(crate) fn new(notify: Notify) -> Self {
        Self {
            notify,
            running: BTreeMap::new(),
        }
    }

    /// Does what the editor asks. Returns what is to be told it at once.
    pub(crate) fn job(&mut self, job: TerminalJob) -> Option<Event> {
        match job {
            TerminalJob::Start {
                buffer,
                process,
                command,
                directory,
                cols,
                rows,
            } => {
                self.closed(buffer);
                #[cfg(feature = "board")]
                if command
                    .first()
                    .is_some_and(|first| first == board_host::ATTACH)
                {
                    let dir = command.get(1).map(Path::new).unwrap_or(Path::new(""));
                    return match attach(dir, cols, rows, (buffer, process), &self.notify) {
                        Ok(terminal) => {
                            self.running.insert(buffer, terminal);
                            None
                        }
                        Err(error) => Some(Event::ProcessEnded {
                            buffer,
                            process,
                            end: ProcessEnd::Failed(format!(
                                "cannot reach the agent's host in {}: {error}",
                                dir.display()
                            )),
                        }),
                    };
                }
                match start(
                    &command,
                    &directory,
                    cols,
                    rows,
                    (buffer, process),
                    &self.notify,
                ) {
                    Ok(terminal) => {
                        self.running.insert(buffer, terminal);
                        None
                    }
                    Err(error) => Some(Event::ProcessEnded {
                        buffer,
                        process,
                        end: ProcessEnd::Failed(format!(
                            "cannot run {}: {error}",
                            command.first().map_or("", String::as_str)
                        )),
                    }),
                }
            }
            TerminalJob::Key { buffer, key, press } => {
                let terminal = self.running.get_mut(&buffer)?;
                let released = press.event == KeyEvent::Release;
                // Only a key the program was sent comes up for it: not one the editor
                // took, nor one pressed before the terminal had the keyboard.
                if released {
                    let at = terminal.held.iter().position(|code| *code == key.code)?;
                    terminal.held.swap_remove(at);
                }
                let modes = {
                    let mut shared = locked(&terminal.shared);
                    // Typing shows where the program is.
                    if !released && shared.screen.offset() > 0 {
                        shared.scrolls.push(isize::MIN);
                    }
                    shared.screen.modes
                };
                let bytes = encode_key_event(key, press, &modes)?;
                if !released && !terminal.held.contains(&key.code) {
                    terminal.held.push(key.code);
                }
                terminal.send(bytes);
                None
            }
            TerminalJob::Scroll { buffer, rows } => {
                let terminal = self.running.get(&buffer)?;
                let mut shared = locked(&terminal.shared);
                let modes = shared.screen.modes;
                if modes.mouse != MouseMode::Off {
                    // A program that asked for the mouse is told of the wheel.
                    let button = if rows > 0 { 64 } else { 65 };
                    for _ in 0..rows.unsigned_abs().min(10) {
                        terminal.send(mouse_report(&modes, button, 0, 0, true));
                    }
                } else if !modes.alternate {
                    shared.scrolls.push(rows);
                }
                None
            }
            TerminalJob::Click { buffer, col, row } => {
                let terminal = self.running.get(&buffer)?;
                let shared = locked(&terminal.shared);
                let modes = shared.screen.modes;
                if modes.mouse != MouseMode::Off {
                    // The release comes as a `Mouse` of its own.
                    terminal.send(mouse_report(&modes, 0, col, row, true));
                    return None;
                }
                let url = links(&shared.screen)
                    .into_iter()
                    .find(|link| link.row == row && (link.col..link.col + link.len).contains(&col))?
                    .url;
                Some(Event::TerminalLink { buffer, url })
            }
            TerminalJob::Mouse {
                buffer,
                col,
                row,
                action,
            } => {
                let terminal = self.running.get(&buffer)?;
                let modes = locked(&terminal.shared).screen.modes;
                if let Some((button, press)) = mouse_move(modes.mouse, action) {
                    terminal.send(mouse_report(&modes, button, col, row, press));
                }
                None
            }
            TerminalJob::Prompt { buffer, forward } => {
                locked(&self.running.get(&buffer)?.shared)
                    .prompt_jumps
                    .push(forward);
                None
            }
            TerminalJob::Copy { buffer, step } => {
                // The emulator's thread does it, as only it can read the scrollback.
                locked(&self.running.get(&buffer)?.shared)
                    .copy_steps
                    .push(step);
                None
            }
            TerminalJob::Paste { buffer, text } => {
                let terminal = self.running.get(&buffer)?;
                let modes = locked(&terminal.shared).screen.modes;
                terminal.send(encode_paste(&text, &modes));
                None
            }
            TerminalJob::Type { buffer, text } => {
                self.running.get(&buffer)?.send(text.into_bytes());
                None
            }
            TerminalJob::Resize { buffer, cols, rows } => {
                let terminal = self.running.get(&buffer)?;
                terminal.resize(cols, rows);
                // The emulator's thread makes it, before it reads more.
                locked(&terminal.shared).resize = Some((cols.into(), rows.into()));
                None
            }
            TerminalJob::Signal { buffer, name } => {
                let signal = signal_named(&name)?;
                self.running.get(&buffer)?.signal(signal);
                None
            }
            TerminalJob::Kill { buffer } => {
                self.running.get(&buffer)?.ask_to_end();
                None
            }
        }
    }

    /// Ends the program of a buffer that is no longer there to show it. An agent's host is
    /// only left: the agent goes on.
    pub(crate) fn closed(&mut self, buffer: BufferId) {
        if let Some(terminal) = self.running.remove(&buffer) {
            terminal.leave();
        }
    }

    /// The screen of a buffer, if it has a terminal. The editor is told of the next
    /// change after this.
    pub(crate) fn snapshot(&self, buffer: BufferId) -> Option<Snapshot> {
        let terminal = self.running.get(&buffer)?;
        terminal.told.store(false, Ordering::Release);
        let shared = locked(&terminal.shared);
        Some(Snapshot {
            screen: shared.screen.clone(),
            history: shared.history,
            copy: shared.copy,
        })
    }

    /// The title a terminal's program set, without telling the editor it was looked at.
    pub(crate) fn title(&self, buffer: BufferId) -> Option<String> {
        let terminal = self.running.get(&buffer)?;
        Some(locked(&terminal.shared).screen.title.clone())
    }
}

impl Drop for Terminals {
    fn drop(&mut self) {
        for terminal in self.running.values() {
            match terminal.backend {
                Backend::Pty { .. } => terminal.signal(Signal::KILL),
                #[cfg(feature = "board")]
                Backend::Host { .. } => terminal.leave(),
            }
        }
    }
}

impl Terminal {
    /// Sends the program what was typed, unless it is not reading.
    fn send(&self, bytes: Vec<u8>) {
        match self.input.try_send(bytes) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => {}
            // Dropping typing is better than holding the editor up.
            Err(TrySendError::Full(_)) => {}
        }
    }

    fn signal(&self, signal: Signal) {
        if self.over.load(Ordering::Acquire) {
            return;
        }
        match &self.backend {
            Backend::Pty { group, .. } => {
                let _ = kill_process_group(*group, signal);
            }
            #[cfg(feature = "board")]
            Backend::Host { socket, .. } => {
                let name = match signal {
                    Signal::INT => "INT",
                    Signal::KILL => "KILL",
                    Signal::HUP => "HUP",
                    Signal::QUIT => "QUIT",
                    Signal::STOP => "STOP",
                    Signal::CONT => "CONT",
                    _ => "TERM",
                };
                tell_host(
                    socket,
                    &board_host::Request::Signal {
                        signal: name.to_owned(),
                    },
                );
            }
        }
    }

    /// Tells the program its screen's new size.
    fn resize(&self, cols: u16, rows: u16) {
        match &self.backend {
            Backend::Pty { master, .. } => {
                let size = Winsize {
                    ws_row: rows,
                    ws_col: cols,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                };
                // A program learns of the new size by the signal this causes.
                let _ = tcsetwinsize(master, size);
            }
            #[cfg(feature = "board")]
            Backend::Host { socket, size } => {
                tell_host(socket, &board_host::Request::Resize { cols, rows });
                size.resize((cols, rows));
            }
        }
        // The emulator's thread makes it, before it reads more.
        locked(&self.shared).resize = Some((cols.into(), rows.into()));
    }

    /// The buffer is gone: a program of its own is ended, an agent's host only left.
    fn leave(&self) {
        match &self.backend {
            Backend::Pty { .. } => self.ask_to_end(),
            #[cfg(feature = "board")]
            Backend::Host { socket, .. } => {
                tell_host(socket, &board_host::Request::Detach);
                let _ = locked_socket(socket).shutdown(std::net::Shutdown::Both);
            }
        }
    }

    /// Hangs up, as closing a terminal does, and makes sure after a while. An agent is asked
    /// to quit (`TERM`): its host ends it, and the run records how.
    fn ask_to_end(&self) {
        let group = match &self.backend {
            Backend::Pty { group, .. } => *group,
            #[cfg(feature = "board")]
            Backend::Host { .. } => return self.signal(Signal::TERM),
        };
        self.signal(Signal::HUP);
        self.signal(Signal::CONT);
        let over = self.over.clone();
        let _ = thread::Builder::new()
            .name("vyne-terminal-end".to_owned())
            .spawn(move || {
                thread::sleep(PATIENCE);
                if !over.load(Ordering::Acquire) {
                    let _ = kill_process_group(group, Signal::KILL);
                }
            });
    }
}

/// What a binary does when asked to start a terminal's program: makes a session of
/// its own with the terminal that is its input as the controlling one, and becomes the
/// program. Returns only if that fails.
///
/// Every binary that can run the server calls this first with its arguments.
pub fn helper(args: &[String]) -> Option<io::Error> {
    let [_, word, program, rest @ ..] = args else {
        return None;
    };
    if word != HELPER {
        return None;
    }
    let started = setsid()
        .map_err(io::Error::from)
        .and_then(|_| ioctl_tiocsctty(io::stdin()).map_err(io::Error::from));
    Some(match started {
        Ok(()) => Command::new(program).args(rest).exec(),
        Err(error) => error,
    })
}

/// Opens a pseudoterminal, starts the program on it and the threads that serve it.
fn start(
    command: &[String],
    directory: &Path,
    cols: u16,
    rows: u16,
    (buffer, process): (BufferId, u64),
    notify: &Notify,
) -> io::Result<Terminal> {
    // In a directory of another machine, the terminal is there (M23).
    let there = vyne_core::remote::Name::of(directory)
        .map(|name| vyne_core::remote::terminal(&name, command))
        .transpose()
        .map_err(io::Error::other)?;
    let local = std::env::temp_dir();
    let (runs, directory) = match &there {
        Some(argv) => (argv.as_slice(), local.as_path()),
        None => (command, directory),
    };
    let (program, arguments) = runs
        .split_first()
        .ok_or_else(|| io::Error::other("it has no command"))?;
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
    let size = Winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    tcsetwinsize(&slave, size)?;
    let me = std::env::current_exe()?;
    let mut child = Command::new(me)
        .arg(HELPER)
        .arg(program)
        .args(arguments)
        .current_dir(directory)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env("TERM_PROGRAM", "vyne")
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave))
        .spawn()?;
    let pid = child.id();
    vyne_script::monitor::track(vyne_script::monitor::Tracked {
        pid,
        name: program.clone(),
        kind: "terminal".to_owned(),
        started_by: "the user, opening a terminal".to_owned(),
        why: command.join(" "),
        group: true,
        stop: vyne_script::monitor::Stop::Allowed(
            "The program in the terminal ends, as C-] k ends it; the buffer stays.".to_owned(),
        ),
    });
    let group = Pid::from_child(&child);
    let shared = Arc::new(Mutex::new(Shared {
        screen: Screen::new(cols.into(), rows.into()),
        history: 0,
        resize: None,
        scrolls: Vec::new(),
        copy_steps: Vec::new(),
        prompt_jumps: Vec::new(),
        copy: None,
    }));
    let told = Arc::new(AtomicBool::new(false));
    let over = Arc::new(AtomicBool::new(false));
    let (input, typed) = mpsc::sync_channel::<Vec<u8>>(WAITING);
    let mut writer = File::from(rustix::io::dup(&master)?);
    let reader = File::from(rustix::io::dup(&master)?);
    let for_replies = input.clone();
    thread::Builder::new()
        .name("vyne-terminal-write".to_owned())
        .spawn(move || {
            for part in typed {
                if writer.write_all(&part).is_err() {
                    break;
                }
            }
        })
        .inspect_err(|_| {
            let _ = child.kill();
        })?;
    let (theirs, told_by, over_by, notify) =
        (shared.clone(), told.clone(), over.clone(), notify.clone());
    thread::Builder::new()
        .name("vyne-terminal-read".to_owned())
        .spawn(move || {
            read_from(
                reader,
                (cols, rows),
                &theirs,
                &told_by,
                &notify,
                buffer,
                &for_replies,
            );
            let end = wait_for(&mut child);
            vyne_script::monitor::forget(pid);
            over_by.store(true, Ordering::Release);
            notify(Event::ProcessEnded {
                buffer,
                process,
                end,
            });
        })?;
    Ok(Terminal {
        shared,
        told,
        backend: Backend::Pty { master, group },
        input,
        over,
        held: Vec::new(),
    })
}

fn signal_named(name: &str) -> Option<Signal> {
    Some(match name {
        "INT" => Signal::INT,
        "TERM" => Signal::TERM,
        "KILL" => Signal::KILL,
        "HUP" => Signal::HUP,
        "QUIT" => Signal::QUIT,
        "STOP" => Signal::STOP,
        "CONT" => Signal::CONT,
        _ => return None,
    })
}

#[cfg(feature = "board")]
fn locked_socket(
    socket: &Mutex<std::os::unix::net::UnixStream>,
) -> MutexGuard<'_, std::os::unix::net::UnixStream> {
    socket.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sends the host a request; its reply is read, and passed over, by the terminal's thread.
#[cfg(feature = "board")]
fn tell_host(socket: &Mutex<std::os::unix::net::UnixStream>, request: &board_host::Request) {
    if let Ok(mut line) = serde_json::to_vec(request) {
        line.push(b'\n');
        let _ = locked_socket(socket).write_all(&line);
    }
}

/// A terminal on an agent's host (M55): attaches, which replays what the host holds, and
/// sends the size, so the agent draws its screen again. What the host streams is fed to the
/// emulator through a pipe, as a program's output is; typing goes to the host as `Input`.
/// The host and its agent outlive it: the end it tells is the host's hanging up, with the
/// agent's exit if it ended.
#[cfg(feature = "board")]
fn attach(
    dir: &Path,
    cols: u16,
    rows: u16,
    (buffer, process): (BufferId, u64),
    notify: &Notify,
) -> io::Result<Terminal> {
    use std::io::BufRead;
    use std::os::unix::net::UnixStream;
    let stream = UnixStream::connect(dir.join(board_host::SOCKET))?;
    let socket = Arc::new(Mutex::new(stream.try_clone()?));
    tell_host(&socket, &board_host::Request::Attach);
    tell_host(&socket, &board_host::Request::Resize { cols, rows });
    let (from_host, mut to_emulator_end) = io::pipe()?;
    let reader = File::from(OwnedFd::from(from_host));
    thread::Builder::new()
        .name("vyne-agent-host-read".to_owned())
        .spawn(move || {
            for line in io::BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                if let Ok(board_host::Reply::Output { data }) = serde_json::from_str(&line)
                    && to_emulator_end
                        .write_all(&board_host::decode(&data))
                        .is_err()
                {
                    break;
                }
            }
        })?;
    let shared = Arc::new(Mutex::new(Shared {
        screen: Screen::new(cols.into(), rows.into()),
        history: 0,
        resize: None,
        scrolls: Vec::new(),
        copy_steps: Vec::new(),
        prompt_jumps: Vec::new(),
        copy: None,
    }));
    let told = Arc::new(AtomicBool::new(false));
    let over = Arc::new(AtomicBool::new(false));
    let (input, typed) = mpsc::sync_channel::<Vec<u8>>(WAITING);
    let writer = socket.clone();
    thread::Builder::new()
        .name("vyne-agent-host-write".to_owned())
        .spawn(move || {
            for part in typed {
                tell_host(
                    &writer,
                    &board_host::Request::Input {
                        data: board_host::encode(&part),
                    },
                );
            }
        })?;
    let for_replies = input.clone();
    let (theirs, told_by, over_by, notify) =
        (shared.clone(), told.clone(), over.clone(), notify.clone());
    let dir_kept = dir.to_path_buf();
    let dir = dir.to_path_buf();
    thread::Builder::new()
        .name("vyne-agent-host-screen".to_owned())
        .spawn(move || {
            read_from(
                reader,
                (cols, rows),
                &theirs,
                &told_by,
                &notify,
                buffer,
                &for_replies,
            );
            over_by.store(true, Ordering::Release);
            let exit: Option<board_host::Exit> = board_host::read_json(&dir.join(board_host::EXIT));
            let end = match exit {
                Some(board_host::Exit {
                    code: Some(code), ..
                }) => ProcessEnd::Exited(code),
                Some(board_host::Exit {
                    signal: Some(signal),
                    ..
                }) => ProcessEnd::Signalled(signal),
                _ => ProcessEnd::Failed(
                    "left: the agent goes on in its host, and opening it again attaches".to_owned(),
                ),
            };
            notify(Event::ProcessEnded {
                buffer,
                process,
                end,
            });
        })?;
    Ok(Terminal {
        shared,
        told,
        backend: Backend::Host {
            socket,
            size: crate::peek::Owner::new(&dir_kept, (cols, rows)),
        },
        input,
        over,
        held: Vec::new(),
    })
}

/// Feeds what the program prints to the screen until it hangs up. The emulator is made
/// and kept here, as some cannot move between threads; the screen it leaves is what the
/// rest of the server reads.
fn read_from(
    mut reader: File,
    (cols, rows): (u16, u16),
    shared: &Mutex<Shared>,
    told: &AtomicBool,
    notify: &Notify,
    buffer: BufferId,
    replies: &SyncSender<Vec<u8>>,
) {
    let mut emulator = emulator(cols.into(), rows.into());
    let mut ports = PortWatcher::default();
    let mut mode: Option<CopyMode> = None;
    let mut part = vec![0; READ];
    loop {
        // Not blocked for good, so that a size asked for is made while it is quiet.
        let ready = rustix::event::poll(
            &mut [rustix::event::PollFd::new(
                &reader,
                rustix::event::PollFlags::IN,
            )],
            Some(&rustix::event::Timespec {
                tv_sec: 0,
                tv_nsec: 16_000_000,
            }),
        );
        let (pending, scrolls, steps, jumps) = {
            let mut shared = locked(shared);
            (
                shared.resize.take(),
                std::mem::take(&mut shared.scrolls),
                std::mem::take(&mut shared.copy_steps),
                std::mem::take(&mut shared.prompt_jumps),
            )
        };
        if !jumps.is_empty() && mode.is_none() {
            for forward in jumps {
                jump_to_prompt(&mut *emulator, forward);
            }
            publish(shared, &*emulator, mode.as_ref());
            notify_once(told, notify, buffer);
        }
        if let Some((cols, rows)) = pending {
            emulator.resize(cols, rows);
            publish(shared, &*emulator, mode.as_ref());
            notify_once(told, notify, buffer);
        }
        if !scrolls.is_empty() {
            for rows in scrolls {
                emulator.scroll(rows);
            }
            publish(shared, &*emulator, mode.as_ref());
            notify_once(told, notify, buffer);
        }
        if !steps.is_empty() {
            let copied: Vec<String> = steps
                .into_iter()
                .filter_map(|step| copy_step(&mut mode, step, &mut *emulator))
                .collect();
            publish(shared, &*emulator, mode.as_ref());
            notify_once(told, notify, buffer);
            for text in copied {
                notify(Event::TerminalCopied { buffer, text });
            }
        }
        if matches!(ready, Ok(0)) {
            continue;
        }
        let length = match reader.read(&mut part) {
            Ok(0) | Err(_) => break,
            Ok(length) => length,
        };
        let mut reply = Vec::new();
        emulator.feed(&part[..length], &mut reply);
        // New output does not move the view copy mode is at.
        if let Some(mode) = &mode {
            set_view(&mut *emulator, mode.offset());
        }
        let found = ports.see(&String::from_utf8_lossy(&part[..length]));
        publish(shared, &*emulator, mode.as_ref());
        if !reply.is_empty() {
            let _ = replies.try_send(reply);
        }
        for port in found {
            notify(Event::TerminalPort { buffer, port });
        }
        notify_once(told, notify, buffer);
        // Reading no faster than the screen can be shown keeps what the editor does
        // with it small, and a program that floods waits at its full terminal.
        thread::sleep(PAUSE);
    }
}

/// Does a step of copy mode, which a start of it begins. Returns what was copied.
fn copy_step(
    mode: &mut Option<CopyMode>,
    step: CopyStep,
    emulator: &mut dyn Emulator,
) -> Option<String> {
    if let CopyStep::Start = step {
        let screen = emulator.screen();
        let (rows, at) = (
            screen.rows,
            Pos {
                row: screen.cursor_row,
                col: screen.cursor_col,
            },
        );
        let prompts = emulator.prompts();
        *mode = Some(CopyMode::new(emulator.text_rows(), rows, at).with_prompts(prompts));
    }
    let copy = mode.as_mut()?;
    let (mut text, mut leave) = (None, false);
    match step {
        CopyStep::Start => {}
        CopyStep::Go(motion, count) => copy.go(motion, count),
        CopyStep::Select(kind) => copy.select(kind),
        CopyStep::Cancel => copy.cancel(),
        CopyStep::Search { text, forward } => {
            copy.search(&text, forward);
        }
        CopyStep::Again(reverse) => {
            copy.again(reverse);
        }
        CopyStep::Yank => (text, leave) = (Some(copy.selection()), true),
        CopyStep::Leave => leave = true,
    }
    if leave {
        *mode = None;
        set_view(emulator, 0);
    } else {
        set_view(emulator, copy.offset());
    }
    text
}

/// Puts the view this many rows back from the live screen.
/// Scrolls the view to the prompt before the one at its top, or after it: the live screen
/// when there is none after.
fn jump_to_prompt(emulator: &mut dyn Emulator, forward: bool) {
    let prompts = emulator.prompts();
    let screen = emulator.screen();
    let history = screen.scrollback_len();
    let top = history.saturating_sub(screen.offset());
    let found = if forward {
        prompts.iter().copied().find(|at| *at > top)
    } else {
        prompts.iter().rev().copied().find(|at| *at < top)
    };
    match (found, forward) {
        (Some(at), _) => set_view(emulator, history.saturating_sub(at)),
        (None, true) => set_view(emulator, 0),
        (None, false) => {}
    }
}

fn set_view(emulator: &mut dyn Emulator, back: usize) {
    emulator.scroll(isize::MIN);
    if back > 0 {
        emulator.scroll(back as isize);
    }
}

fn publish(shared: &Mutex<Shared>, emulator: &dyn Emulator, mode: Option<&CopyMode>) {
    let screen = emulator.screen();
    let mut shared = locked(shared);
    shared.copy = mode.map(CopyMode::view);
    shared.history = screen.scrollback_len();
    shared.screen = screen.without_history();
}

fn notify_once(told: &AtomicBool, notify: &Notify, buffer: BufferId) {
    if !told.swap(true, Ordering::AcqRel) {
        notify(Event::TerminalChanged { buffer });
    }
}

fn wait_for(child: &mut Child) -> ProcessEnd {
    match child.wait() {
        Ok(status) => match (status.code(), status.signal()) {
            (Some(code), _) => ProcessEnd::Exited(code),
            (None, Some(signal)) => ProcessEnd::Signalled(signal),
            (None, None) => ProcessEnd::Failed("it ended in no known way".to_owned()),
        },
        Err(error) => ProcessEnd::Failed(error.to_string()),
    }
}

/// The capability a client names to be sent terminal screens.
pub const CAPABILITY: &str = "terminal";

fn packed(colour: vyne_core::terminal::Colour) -> u32 {
    use vyne_core::terminal::Colour;
    match colour {
        Colour::Default => 0,
        Colour::Palette(n) => 1 << 24 | u32::from(n),
        Colour::Rgb(r, g, b) => 2 << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
    }
}

/// A screen as the wire has it: runs of cells drawn alike, without the blanks at the
/// ends of rows that have no colour.
pub(crate) fn wire(
    screen: &Screen,
    history: usize,
    ended: Option<(String, bool)>,
    copy: Option<View>,
) -> vyne_protocol::TermScreen {
    use vyne_core::terminal::{Cell, CursorShape, MouseMode};
    let mut runs: Vec<vyne_protocol::TermRun> = Vec::new();
    for row in 0..screen.rows {
        let cells = screen.row(row);
        let plain = |cell: &Cell| *cell == Cell::BLANK;
        let end = cells
            .iter()
            .rposition(|cell| !plain(cell))
            .map_or(0, |at| at + 1);
        let mut current: Option<vyne_protocol::TermRun> = None;
        for (col, cell) in cells[..end].iter().enumerate() {
            let (fg, bg) = (packed(cell.fg), packed(cell.bg));
            match &mut current {
                Some(run) if (run.fg, run.bg, run.attrs) == (fg, bg, cell.attrs) => {
                    if cell.ch != '\0' {
                        run.text.push(cell.ch);
                    }
                }
                _ => {
                    runs.extend(current.take());
                    current = Some(vyne_protocol::TermRun {
                        row: row as u16,
                        col: col as u16,
                        text: if cell.ch == '\0' {
                            String::new()
                        } else {
                            cell.ch.to_string()
                        },
                        fg,
                        bg,
                        attrs: cell.attrs,
                    });
                }
            }
        }
        runs.extend(current);
    }
    vyne_protocol::TermScreen {
        cols: screen.cols as u16,
        rows: screen.rows as u16,
        revision: screen.revision,
        runs,
        cursor: match copy {
            // The copy cursor is what is shown, a block, where the program's is not.
            Some(copy) => Some((copy.col as u16, copy.row as u16)),
            None => (screen.cursor_visible && screen.offset() == 0)
                .then_some((screen.cursor_col as u16, screen.cursor_row as u16)),
        },
        offset: screen.offset() as u32,
        copy: copy.map(|copy| vyne_protocol::TermCopy {
            cursor: (copy.col as u16, copy.row as u16),
            mark: copy.mark.map(|(row, col)| (col as u16, row as i32)),
            lines: copy.kind == vyne_core::terminal::copy::Kind::Lines,
        }),
        keyboard: screen.modes.keyboard.current(),
        links: links(screen)
            .into_iter()
            .map(|link| vyne_protocol::TermLink {
                row: link.row,
                col: link.col,
                len: link.len,
                url: link.url,
            })
            .collect(),
        shape: match screen.cursor_shape {
            _ if copy.is_some() => 0,
            CursorShape::Block => 0,
            CursorShape::Bar => 1,
            CursorShape::Underline => 2,
        },
        title: screen.title.clone(),
        mouse: match screen.modes.mouse {
            MouseMode::Off => 0,
            MouseMode::Clicks => 1,
            MouseMode::Drags => 2,
            MouseMode::Motion => 3,
        },
        history: history as u32,
        failed: ended.as_ref().is_some_and(|(_, ok)| !ok),
        ended: ended.map(|(line, _)| line),
    }
}

impl Terminals {
    /// Puts the screens of the terminals a view shows in it, for a client that asked.
    pub(crate) fn attach(
        &self,
        view: &mut vyne_protocol::View,
        editor: &vyne_core::Editor,
        capabilities: &vyne_protocol::Capabilities,
    ) {
        if !capabilities.draws(CAPABILITY, 1) {
            return;
        }
        fn each(
            element: &mut vyne_protocol::Element,
            f: &mut dyn FnMut(&mut vyne_protocol::TextWindow),
        ) {
            match element {
                vyne_protocol::Element::Window(window) => f(window),
                vyne_protocol::Element::Node(node) => {
                    node.children.iter_mut().for_each(|child| each(child, f))
                }
            }
        }
        each(&mut view.root, &mut |window| {
            let buffer = BufferId(window.buffer);
            if let Some(snapshot) = self.snapshot(buffer) {
                let ended = editor
                    .terminal_exit(buffer)
                    .map(|(line, _, ok)| (line.clone(), *ok));
                window.terminal = Some(Box::new(wire(
                    &snapshot.screen,
                    snapshot.history,
                    ended,
                    snapshot.copy,
                )));
            }
            for tab in &mut window.tabs {
                if let Some(title) = self.title(BufferId(tab.buffer)) {
                    let name = if title.is_empty() {
                        tab.label.clone()
                    } else {
                        title
                    };
                    tab.label = format!("❯ {name}");
                }
            }
        });
    }
}

/// A web address found in the text of a terminal, in cells.
pub(crate) struct Link {
    pub row: u16,
    pub col: u16,
    pub len: u16,
    pub url: String,
}

/// The `http` and `https` addresses in the rows on view: those printed, and the OSC 8
/// links whose targets [`vyne_core::terminal::safe_link`] lets through.
pub(crate) fn links(screen: &Screen) -> Vec<Link> {
    let mut found = Vec::new();
    for row in 0..screen.rows {
        // Each character and the cell it starts in.
        let cells = screen.row(row);
        let chars: Vec<(usize, char)> = cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.ch != '\0')
            .map(|(col, cell)| (col, cell.ch))
            .collect();
        let text: String = chars.iter().map(|(_, c)| *c).collect();
        let mut from = 0;
        while let Some(at) = ["https://", "http://"]
            .iter()
            .filter_map(|p| text[from..].find(p))
            .min()
            .map(|n| n + from)
        {
            let rest = &text[at..];
            let end = rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`' | '\\')
                })
                .unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':', ')', ']', '!', '?']);
            let scheme = if url.starts_with("https") { 8 } else { 7 };
            if url.len() > scheme && url.len() <= 2000 {
                let first = text[..at].chars().count();
                let last = first + url.chars().count();
                let col = chars[first].0;
                let stop = chars.get(last).map_or(cells.len(), |(col, _)| *col);
                found.push(Link {
                    row: row as u16,
                    col: col as u16,
                    len: (stop - col) as u16,
                    url: url.to_owned(),
                });
            }
            from = at + end.max(1);
        }
        // OSC 8 links, whose targets the emulator kept only if safe; a text address
        // inside one gives way to it.
        let mut col = 0;
        while col < cells.len() {
            let link = cells[col].link;
            let stop = (col..cells.len())
                .find(|&n| cells[n].link != link)
                .unwrap_or(cells.len());
            if let Some(url) = screen.link(link) {
                let (start, end) = (col as u16, stop as u16);
                found.retain(|one: &Link| {
                    one.row != row as u16 || one.col + one.len <= start || one.col >= end
                });
                found.push(Link {
                    row: row as u16,
                    col: start,
                    len: end - start,
                    url: url.to_owned(),
                });
            }
            col = stop;
        }
    }
    found
}

/// The button and press of the report for what the mouse did, if the program asked to
/// be told of it: a drag is the left button (0) with 32 added, a move with no button
/// held is 35.
fn mouse_move(mode: MouseMode, action: MouseMove) -> Option<(u8, bool)> {
    match (action, mode) {
        (_, MouseMode::Off) => None,
        (MouseMove::Release, _) => Some((0, false)),
        (MouseMove::Drag, MouseMode::Drags | MouseMode::Motion) => Some((32, true)),
        (MouseMove::Motion, MouseMode::Motion) => Some((35, true)),
        _ => None,
    }
}

/// What a mouse report for a button at a cell is, in the form the program asked for
/// (the press of button 0 is a left click; 64 and 65 are the wheel).
fn mouse_report(modes: &Modes, button: u8, col: u16, row: u16, press: bool) -> Vec<u8> {
    let (x, y) = (u32::from(col) + 1, u32::from(row) + 1);
    if modes.mouse_sgr {
        let last = if press { 'M' } else { 'm' };
        return format!("\x1b[<{button};{x};{y}{last}").into_bytes();
    }
    // The old form has no room beyond 223, and no way to say which button went up.
    let button = if press { button } else { 3 };
    match (u8::try_from(x + 32), u8::try_from(y + 32)) {
        (Ok(x), Ok(y)) => vec![0x1b, b'[', b'M', 32 + button, x, y],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyne_core::terminal::Basic;

    /// A host that answers `Attach` with what it holds, and records every other request.
    #[cfg(feature = "board")]
    fn fake_host(dir: &Path) -> std::sync::mpsc::Receiver<board_host::Request> {
        use std::io::BufRead;
        let listener =
            std::os::unix::net::UnixListener::bind(dir.join(board_host::SOCKET)).unwrap();
        let (told, heard) = mpsc::channel();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            for line in io::BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                let request: board_host::Request = serde_json::from_str(&line).unwrap();
                if request == board_host::Request::Attach {
                    let output = board_host::Reply::Output {
                        data: board_host::encode(b"agent says hi\r\n> "),
                    };
                    let mut line = serde_json::to_vec(&output).unwrap();
                    line.push(b'\n');
                    writer.write_all(&line).unwrap();
                }
                if told.send(request).is_err() {
                    break;
                }
            }
        });
        heard
    }

    #[cfg(feature = "board")]
    #[test]
    fn an_agents_terminal_replays_its_host_types_to_it_and_only_leaves_it() {
        let dir = std::env::temp_dir().join(format!("vyne-attach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let heard = fake_host(&dir);
        let mut terminals = Terminals::new(Arc::new(|_| {}));
        let buffer = BufferId(7);
        let start = TerminalJob::Start {
            buffer,
            process: 1,
            command: vec![
                board_host::ATTACH.to_owned(),
                dir.to_string_lossy().into_owned(),
            ],
            directory: dir.clone(),
            cols: 40,
            rows: 5,
        };
        assert!(terminals.job(start).is_none());
        let wait = Duration::from_secs(5);
        assert_eq!(
            heard.recv_timeout(wait).unwrap(),
            board_host::Request::Attach
        );
        // The size is sent, so the agent draws its screen again.
        assert_eq!(
            heard.recv_timeout(wait).unwrap(),
            board_host::Request::Resize { cols: 40, rows: 5 }
        );
        let deadline = std::time::Instant::now() + wait;
        while !terminals.snapshot(buffer).unwrap().screen.text()[0].starts_with("agent says hi") {
            assert!(std::time::Instant::now() < deadline, "nothing replayed");
            thread::sleep(Duration::from_millis(20));
        }
        terminals.job(TerminalJob::Type {
            buffer,
            text: "go\r".to_owned(),
        });
        assert_eq!(
            heard.recv_timeout(wait).unwrap(),
            board_host::Request::Input {
                data: board_host::encode(b"go\r")
            }
        );
        terminals.job(TerminalJob::Resize {
            buffer,
            cols: 60,
            rows: 9,
        });
        assert_eq!(
            heard.recv_timeout(wait).unwrap(),
            board_host::Request::Resize { cols: 60, rows: 9 }
        );
        // Stopping asks the host to end the agent; closing the buffer only leaves it.
        terminals.job(TerminalJob::Kill { buffer });
        assert_eq!(
            heard.recv_timeout(wait).unwrap(),
            board_host::Request::Signal {
                signal: "TERM".to_owned()
            }
        );
        terminals.closed(buffer);
        assert_eq!(
            heard.recv_timeout(wait).unwrap(),
            board_host::Request::Detach
        );
        assert!(
            heard.recv_timeout(Duration::from_millis(300)).is_err(),
            "nothing more"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn screen(text: &[u8]) -> Screen {
        let mut emulator = Basic::new(80, 4);
        emulator.feed(text, &mut Vec::new());
        emulator.screen().clone()
    }

    #[test]
    fn osc_8_links_are_links_only_to_web_addresses() {
        let found = links(&screen(
            b"\x1b]8;;https://a.example/x\x07here\x1b]8;;\x07 \x1b]8;id=1;javascript:alert(1)\x07no\x1b]8;;\x07 \x1b]8;;http://b.example\x07see http://c.example\x1b]8;;\x07",
        ));
        let urls: Vec<(&str, u16, u16)> = found
            .iter()
            .map(|l| (l.url.as_str(), l.col, l.len))
            .collect();
        assert_eq!(
            urls,
            [("https://a.example/x", 0, 4), ("http://b.example", 8, 20)]
        );
    }

    #[test]
    fn web_addresses_are_found_without_the_stops_that_follow_them() {
        let found = links(&screen(
            b"see (https://example.com/a?b=1). and http://localhost:3000, x\r\nftp://no",
        ));
        let urls: Vec<(&str, u16, u16, u16)> = found
            .iter()
            .map(|l| (l.url.as_str(), l.row, l.col, l.len))
            .collect();
        assert_eq!(
            urls,
            [
                ("https://example.com/a?b=1", 0, 5, 25),
                ("http://localhost:3000", 0, 37, 21)
            ]
        );
    }

    #[test]
    fn a_click_is_reported_in_the_form_the_program_asked_for() {
        let sgr = Modes {
            mouse: MouseMode::Clicks,
            mouse_sgr: true,
            ..Modes::default()
        };
        assert_eq!(mouse_report(&sgr, 0, 4, 2, true), b"\x1b[<0;5;3M");
        assert_eq!(mouse_report(&sgr, 0, 4, 2, false), b"\x1b[<0;5;3m");
        let old = Modes {
            mouse: MouseMode::Clicks,
            ..Modes::default()
        };
        assert_eq!(
            mouse_report(&old, 0, 4, 2, true),
            [0x1b, b'[', b'M', 32, 37, 35]
        );
        assert!(mouse_report(&old, 0, 400, 2, true).is_empty());
    }

    #[test]
    fn drags_and_moves_go_only_to_a_program_that_asked_for_them() {
        use MouseMove::{Drag, Motion, Release};
        assert_eq!(mouse_move(MouseMode::Off, Release), None);
        assert_eq!(mouse_move(MouseMode::Clicks, Release), Some((0, false)));
        assert_eq!(mouse_move(MouseMode::Clicks, Drag), None);
        assert_eq!(mouse_move(MouseMode::Drags, Drag), Some((32, true)));
        assert_eq!(mouse_move(MouseMode::Drags, Motion), None);
        assert_eq!(mouse_move(MouseMode::Motion, Motion), Some((35, true)));
    }
}
