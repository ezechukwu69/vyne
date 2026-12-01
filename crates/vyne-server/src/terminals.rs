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
use vyne_core::terminal::{Basic, Emulator, PortWatcher, Screen, encode_key, encode_paste};
use vyne_core::{BufferId, Event, ProcessEnd, TerminalJob};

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
    emulator: Box<dyn Emulator>,
    ports: PortWatcher,
}

pub(crate) struct Terminal {
    shared: Arc<Mutex<Shared>>,
    /// Whether the editor has been told of a change since it last looked.
    told: Arc<AtomicBool>,
    master: OwnedFd,
    input: SyncSender<Vec<u8>>,
    group: Pid,
    over: Arc<AtomicBool>,
}

/// A screen as the editor sees it at one moment.
#[derive(Clone)]
pub(crate) struct Snapshot {
    pub screen: Screen,
}

pub(crate) struct Terminals {
    notify: Notify,
    running: BTreeMap<BufferId, Terminal>,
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
                match start(&command, &directory, cols, rows, (buffer, process), &self.notify) {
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
            TerminalJob::Key { buffer, key } => {
                let terminal = self.running.get(&buffer)?;
                let modes = locked(&terminal.shared).emulator.screen().modes;
                let bytes = encode_key(key, &modes)?;
                terminal.send(bytes);
                None
            }
            TerminalJob::Paste { buffer, text } => {
                let terminal = self.running.get(&buffer)?;
                let modes = locked(&terminal.shared).emulator.screen().modes;
                terminal.send(encode_paste(&text, &modes));
                None
            }
            TerminalJob::Resize { buffer, cols, rows } => {
                let terminal = self.running.get(&buffer)?;
                let size = Winsize {
                    ws_row: rows,
                    ws_col: cols,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                };
                // A program learns of the new size by the signal this causes.
                let _ = tcsetwinsize(&terminal.master, size);
                let mut shared = locked(&terminal.shared);
                shared.emulator.screen_mut().resize(cols.into(), rows.into());
                None
            }
            TerminalJob::Signal { buffer, name } => {
                let signal = match name.as_str() {
                    "INT" => Signal::INT,
                    "TERM" => Signal::TERM,
                    "KILL" => Signal::KILL,
                    "HUP" => Signal::HUP,
                    "QUIT" => Signal::QUIT,
                    "STOP" => Signal::STOP,
                    "CONT" => Signal::CONT,
                    _ => return None,
                };
                self.running.get(&buffer)?.signal(signal);
                None
            }
            TerminalJob::Kill { buffer } => {
                self.running.get(&buffer)?.ask_to_end();
                None
            }
        }
    }

    /// Ends the program of a buffer that is no longer there to show it.
    pub(crate) fn closed(&mut self, buffer: BufferId) {
        if let Some(terminal) = self.running.remove(&buffer) {
            terminal.ask_to_end();
        }
    }

    /// The screen of a buffer, if it has a terminal. The editor is told of the next
    /// change after this.
    pub(crate) fn snapshot(&self, buffer: BufferId) -> Option<Snapshot> {
        let terminal = self.running.get(&buffer)?;
        terminal.told.store(false, Ordering::Release);
        let screen = locked(&terminal.shared).emulator.screen().clone();
        Some(Snapshot { screen })
    }
}

impl Drop for Terminals {
    fn drop(&mut self) {
        for terminal in self.running.values() {
            terminal.signal(Signal::KILL);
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
        if !self.over.load(Ordering::Acquire) {
            let _ = kill_process_group(self.group, signal);
        }
    }

    /// Hangs up, as closing a terminal does, and makes sure after a while.
    fn ask_to_end(&self) {
        self.signal(Signal::HUP);
        self.signal(Signal::CONT);
        let (group, over) = (self.group, self.over.clone());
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
    let (program, arguments) = command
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
    let group = Pid::from_child(&child);
    let shared = Arc::new(Mutex::new(Shared {
        emulator: Box::new(Basic::new(cols.into(), rows.into())),
        ports: PortWatcher::default(),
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
    let (theirs, told_by, over_by, notify) = (shared.clone(), told.clone(), over.clone(), notify.clone());
    thread::Builder::new()
        .name("vyne-terminal-read".to_owned())
        .spawn(move || {
            read_from(reader, &theirs, &told_by, &notify, buffer, &for_replies);
            let end = wait_for(&mut child);
            over_by.store(true, Ordering::Release);
            notify(Event::ProcessEnded { buffer, process, end });
        })?;
    Ok(Terminal {
        shared,
        told,
        master,
        input,
        group,
        over,
    })
}

/// Feeds what the program prints to the screen until it hangs up.
fn read_from(
    mut reader: File,
    shared: &Mutex<Shared>,
    told: &AtomicBool,
    notify: &Notify,
    buffer: BufferId,
    replies: &SyncSender<Vec<u8>>,
) {
    let mut part = vec![0; READ];
    loop {
        let length = match reader.read(&mut part) {
            Ok(0) | Err(_) => break,
            Ok(length) => length,
        };
        let mut reply = Vec::new();
        let ports = {
            let mut shared = locked(shared);
            shared.emulator.feed(&part[..length], &mut reply);
            shared.ports.see(&String::from_utf8_lossy(&part[..length]))
        };
        if !reply.is_empty() {
            let _ = replies.try_send(reply);
        }
        for port in ports {
            notify(Event::TerminalPort { buffer, port });
        }
        if !told.swap(true, Ordering::AcqRel) {
            notify(Event::TerminalChanged { buffer });
        }
        // Reading no faster than the screen can be shown keeps what the editor does
        // with it small, and a program that floods waits at its full terminal.
        thread::sleep(PAUSE);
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
pub(crate) fn wire(screen: &Screen, ended: Option<String>) -> vyne_protocol::TermScreen {
    use vyne_core::terminal::{Cell, CursorShape, MouseMode};
    let mut runs: Vec<vyne_protocol::TermRun> = Vec::new();
    for row in 0..screen.rows {
        let cells = screen.row(row);
        let plain = |cell: &Cell| *cell == Cell::BLANK;
        let end = cells.iter().rposition(|cell| !plain(cell)).map_or(0, |at| at + 1);
        let mut current: Option<vyne_protocol::TermRun> = None;
        for (col, cell) in cells[..end].iter().enumerate() {
            let (fg, bg) = (packed(cell.fg), packed(cell.bg));
            match &mut current {
                Some(run) if (run.fg, run.bg, run.attrs) == (fg, bg, cell.attrs) => run.text.push(cell.ch),
                _ => {
                    runs.extend(current.take());
                    current = Some(vyne_protocol::TermRun {
                        row: row as u16,
                        col: col as u16,
                        text: cell.ch.to_string(),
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
        cursor: screen
            .cursor_visible
            .then_some((screen.cursor_col as u16, screen.cursor_row as u16)),
        shape: match screen.cursor_shape {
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
        history: screen.scrollback_len() as u32,
        ended,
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
        fn each(element: &mut vyne_protocol::Element, f: &mut dyn FnMut(&mut vyne_protocol::TextWindow)) {
            match element {
                vyne_protocol::Element::Window(window) => f(window),
                vyne_protocol::Element::Node(node) => node.children.iter_mut().for_each(|child| each(child, f)),
            }
        }
        each(&mut view.root, &mut |window| {
            let buffer = BufferId(window.buffer);
            if let Some(snapshot) = self.snapshot(buffer) {
                let ended = editor.terminal_ended(buffer);
                window.terminal = Some(Box::new(wire(&snapshot.screen, ended)));
            }
        });
    }
}
