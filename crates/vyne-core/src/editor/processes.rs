//! The programs scripts have running, whose output the editor writes into buffers of
//! their own. The server runs them: see `docs/features/processes.md`.

use std::path::PathBuf;

use super::{Editor, Effect, SessionId};
use crate::BufferId;
use crate::ansi::Printed;
use crate::text::Text;

/// The most bytes a process's buffer holds; the oldest go first.
pub const OUTPUT_BYTES: usize = 4 * 1024 * 1024;
/// The most stretches of it that keep their faces.
const OUTPUT_FACES: usize = 20_000;
/// The signals a process can be sent, by the names they are given.
pub const SIGNALS: [&str; 9] = [
    "INT", "TERM", "KILL", "HUP", "QUIT", "STOP", "CONT", "USR1", "USR2",
];

/// What is to be done with the programs whose output goes into buffers. Each is run
/// in a group of its own, so that what it starts is signalled and ended with it.
#[derive(Clone, Debug)]
pub enum ProcessJob {
    /// Run this command in this directory, ending any that wrote into the buffer.
    /// What it prints is an [`crate::Event::ProcessOutput`] of its number, and its
    /// end an [`crate::Event::ProcessEnded`].
    Start {
        buffer: BufferId,
        /// The name of the buffer, which says what started it.
        label: String,
        process: u64,
        command: Vec<String>,
        directory: PathBuf,
        /// Whether it reads what [`ProcessJob::Write`] gives it. Otherwise it has
        /// nothing to read.
        input: bool,
    },
    /// Give the process of a buffer this to read, after what it was given before.
    Write { buffer: BufferId, text: String },
    /// Tell the process of a buffer that there is no more for it to read.
    EndInput { buffer: BufferId },
    /// Send one of [`SIGNALS`] to the process of a buffer and all it started.
    Signal { buffer: BufferId, name: String },
    /// End the process of a buffer and all it started, asking first and then not.
    Kill { buffer: BufferId },
}

/// What is to be done with the programs that run on a pseudoterminal, whose screen the
/// server keeps: see `docs/decisions/0030-embedded-terminal.md`.
#[derive(Clone, Debug)]
pub enum TerminalJob {
    /// Run this command in this directory on a terminal of this size, ending any that
    /// ran in the buffer. Its end is an [`crate::Event::ProcessEnded`] of `process`.
    Start {
        buffer: BufferId,
        process: u64,
        command: Vec<String>,
        directory: PathBuf,
        cols: u16,
        rows: u16,
    },
    /// A key typed in the terminal, which the program is sent as the modes it asked
    /// for say.
    Key { buffer: BufferId, key: crate::Key },
    /// Text for the program to read as it is, as a paste if it asked for pastes.
    Paste { buffer: BufferId, text: String },
    Resize { buffer: BufferId, cols: u16, rows: u16 },
    Signal { buffer: BufferId, name: String },
    Kill { buffer: BufferId },
}

/// The size a terminal has until its window says what fits.
pub const TERMINAL_SIZE: (u16, u16) = (80, 24);
/// The key that makes the next one an editor key, in a terminal.
pub const TERMINAL_ESCAPE: &str = "C-]";

/// How a process ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessEnd {
    Exited(i32),
    /// The number of the signal that ended it.
    Signalled(i32),
    /// It could not be run, or not be waited for.
    Failed(String),
}

impl ProcessEnd {
    /// The line that ends its output, and the face of it.
    fn said(&self) -> (String, &'static str) {
        match self {
            Self::Exited(0) => ("Finished".to_owned(), "success"),
            Self::Exited(code) => (format!("Exited with code {code}"), "error"),
            Self::Signalled(signal) => (format!("Ended by signal {signal}"), "error"),
            Self::Failed(why) => (format!("Failed: {why}"), "error"),
        }
    }

    /// How a script is told of it.
    fn told(&self) -> [String; 2] {
        let (kind, detail) = match self {
            Self::Exited(code) => ("exited", code.to_string()),
            Self::Signalled(signal) => ("signalled", signal.to_string()),
            Self::Failed(why) => ("failed", why.clone()),
        };
        [kind.to_owned(), detail]
    }
}

#[derive(Debug)]
pub(super) struct Running {
    /// Told apart from any other that has written into the same buffer.
    process: u64,
    session: SessionId,
    /// The command told of its end, if any.
    then: String,
    /// Whether that command is told of output too.
    follow: bool,
    /// Whether it was started to read input.
    input: bool,
    pub(super) ended: bool,
    /// What the command is yet to be told, once its session is free.
    told: Option<Vec<String>>,
    /// The size of the terminal it runs on, if it runs on one.
    pub(super) terminal: Option<(u16, u16)>,
}

/// A program a script asks to have run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// The name of the buffer its output goes to the end of.
    pub buffer: String,
    pub command: Vec<String>,
    pub directory: PathBuf,
    /// The command told how it ended, or none if empty.
    pub then: String,
    /// Whether that command is told of output as it comes, too.
    pub follow: bool,
    /// Whether it reads what is sent to it.
    pub input: bool,
    /// Whether it runs on a terminal, whose screen is shown in place of text.
    pub terminal: bool,
}

impl Editor {
    /// Has a program run for a session.
    pub(super) fn start_process(
        &mut self,
        session: SessionId,
        program: Program,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let name = &program.buffer;
        let found = self.buffers.iter().find(|(_, open)| &open.name == name);
        let buffer = match found {
            Some((&id, open)) if open.read_only && open.path.is_none() && id != self.messages => id,
            Some(_) => return Err(format!("{name} is not for Vyne to write in")),
            None => self.add_log(name),
        };
        let open = self.buffers.get_mut(&buffer).expect("it is there");
        open.buffer.keep_little();
        self.next_process += 1;
        let process = self.next_process;
        let running = Running {
            process,
            session,
            then: program.then,
            follow: program.follow,
            input: program.input,
            ended: false,
            told: None,
            terminal: program.terminal.then_some(TERMINAL_SIZE),
        };
        self.processes.insert(buffer, running);
        if program.terminal {
            let (cols, rows) = TERMINAL_SIZE;
            let (command, directory) = (program.command, program.directory);
            let job = TerminalJob::Start { buffer, process, command, directory, cols, rows };
            effects.push(Effect::Terminal(job));
            return Ok(());
        }
        effects.push(Effect::Process(ProcessJob::Start {
            buffer,
            label: program.buffer.clone(),
            process,
            command: program.command,
            directory: program.directory,
            input: program.input,
        }));
        Ok(())
    }

    /// Sends a signal to the process of the buffer of a name, or with none ends it.
    pub(super) fn signal_process(
        &mut self,
        name: &str,
        signal: Option<String>,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let buffer = self.running_in(name)?;
        if self.processes[&buffer].terminal.is_some() {
            effects.push(Effect::Terminal(match signal {
                Some(name) => TerminalJob::Signal { buffer, name },
                None => TerminalJob::Kill { buffer },
            }));
            return Ok(());
        }
        effects.push(Effect::Process(match signal {
            Some(name) => ProcessJob::Signal { buffer, name },
            None => ProcessJob::Kill { buffer },
        }));
        Ok(())
    }

    /// Gives the process of the buffer of a name more to read, adding it to the
    /// buffer too with `echo`, or with no text ends its input.
    pub(super) fn write_process(
        &mut self,
        name: &str,
        text: Option<String>,
        echo: bool,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let buffer = self.running_in(name)?;
        if !self.processes[&buffer].input {
            return Err(format!("{name} was not started to read input"));
        }
        let terminal = self.processes[&buffer].terminal.is_some();
        let Some(text) = text else {
            if !terminal {
                effects.push(Effect::Process(ProcessJob::EndInput { buffer }));
            }
            return Ok(());
        };
        if terminal {
            // The screen shows what the program makes of it, so there is no echo.
            let job = TerminalJob::Paste { buffer, text };
            effects.push(Effect::Terminal(job));
            return Ok(());
        }
        // A pipe shows nothing of what goes into it.
        if echo {
            let printed = Printed {
                text: text.clone(),
                faces: Vec::new(),
                rewind: false,
            };
            self.write_output(buffer, printed, effects);
        }
        effects.push(Effect::Process(ProcessJob::Write { buffer, text }));
        Ok(())
    }

    /// The buffer of a name, if a process is running into it.
    fn running_in(&self, name: &str) -> Result<BufferId, String> {
        let mut all = self.buffers.iter();
        let found = all.find(|(_, open)| open.name == name);
        let buffer = found.map(|(&id, _)| id).filter(|id| {
            let running = self.processes.get(id);
            running.is_some_and(|running| !running.ended)
        });
        buffer.ok_or_else(|| format!("No process is running in {name}"))
    }

    /// Takes a part of what a process printed.
    pub(super) fn process_output(
        &mut self,
        buffer: BufferId,
        process: u64,
        printed: Printed,
        effects: &mut Vec<Effect>,
    ) {
        let running = self.processes.get_mut(&buffer);
        let Some(running) = running.filter(|one| one.process == process && !one.ended) else {
            return;
        };
        if running.follow && !running.then.is_empty() {
            let name = self.buffers.get(&buffer).map(|open| open.name.clone());
            running.told = name.map(|name| vec!["output".to_owned(), name]);
        }
        self.write_output(buffer, printed, effects);
    }

    pub(super) fn process_ended(
        &mut self,
        buffer: BufferId,
        process: u64,
        end: ProcessEnd,
        effects: &mut Vec<Effect>,
    ) {
        let running = self.processes.get_mut(&buffer);
        let Some(running) = running.filter(|one| one.process == process && !one.ended) else {
            return;
        };
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        running.ended = true;
        if running.then.is_empty() {
            self.processes.remove(&buffer);
        } else {
            let mut told = vec!["ended".to_owned(), open.name.clone()];
            told.extend(end.told());
            running.told = Some(told);
        }
        let text = open.buffer.text();
        // The last line is empty when what came before it was ended.
        let last = text.line_range(text.line_count() - 1);
        let gap = if last.is_empty() { "\n" } else { "\n\n" };
        let (line, face) = end.said();
        let faces = vec![(gap.len()..gap.len() + line.len(), face)];
        let printed = Printed {
            text: format!("{gap}{line}\n"),
            faces,
            rewind: false,
        };
        self.write_output(buffer, printed, effects);
    }

    /// Adds output to a buffer, over the line unfinished if it says so.
    pub(super) fn write_output(
        &mut self,
        buffer: BufferId,
        printed: Printed,
        effects: &mut Vec<Effect>,
    ) {
        let Some(open) = self.buffers.get_mut(&buffer) else {
            return;
        };
        let now = open.buffer.version();
        let held = open.faces.take().filter(|(version, _)| *version == now);
        let mut faces = held.map(|(_, faces)| faces).unwrap_or_default();
        let text = open.buffer.text();
        let from = match printed.rewind {
            true => text.line_range(text.line_count() - 1).start,
            false => text.len(),
        };
        faces.retain_mut(|(range, _)| {
            range.end = range.end.min(from);
            range.start < range.end
        });
        let new = printed.faces.into_iter();
        faces.extend(new.map(|(range, face)| (from + range.start..from + range.end, face)));
        let cut = self.extend_log(buffer, from, printed.text, too_much, effects);
        faces.retain_mut(|(range, _)| {
            *range = range.start.saturating_sub(cut)..range.end.saturating_sub(cut);
            range.start < range.end
        });
        let many = faces.len().saturating_sub(OUTPUT_FACES);
        faces.drain(..many);
        let open = self
            .buffers
            .get_mut(&buffer)
            .expect("it was just written to");
        open.faces = Some((open.buffer.version(), faces));
    }

    /// Tells a session's command what has come of its process, once the session is
    /// free to run it.
    pub(super) fn settle_processes(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let free = self.sessions.get(&session);
        if !free.is_some_and(|state| state.free()) {
            return;
        }
        let mut mine = self.processes.iter_mut();
        let ready = mine.find(|(_, one)| one.session == session && one.told.is_some());
        let Some((&buffer, running)) = ready else {
            return;
        };
        let data = running.told.take().expect("it was found by it");
        let command = running.then.clone();
        if running.ended {
            self.processes.remove(&buffer);
        }
        self.tell(session, &command, None, &data, effects);
    }
}

/// How much of the start of a process's buffer is to go: enough, once it is full, to
/// leave room for a while, in whole lines where there are any.
fn too_much(text: &Text) -> usize {
    let len = text.len();
    if len <= OUTPUT_BYTES {
        return 0;
    }
    let from = text.floor_char_boundary(len - OUTPUT_BYTES / 4 * 3);
    let next = text.line_of(from) + 1;
    match next < text.line_count() {
        true => text.line_range(next).start,
        false => from,
    }
}

impl Editor {
    /// Whether a program runs on a terminal in this buffer.
    #[must_use]
    pub fn is_terminal(&self, buffer: BufferId) -> bool {
        self.processes.get(&buffer).is_some_and(|running| running.terminal.is_some())
    }

    /// The line a terminal that has ended leaves under its last screen, if it has.
    #[must_use]
    pub fn terminal_ended(&self, buffer: BufferId) -> Option<String> {
        let running = self.processes.get(&buffer)?;
        running.terminal.is_some().then_some(())?;
        let open = self.buffers.get(&buffer)?;
        let text = open.buffer.text();
        let last = text.line_range(text.line_count().saturating_sub(2));
        running.ended.then(|| text.slice(last).unwrap_or_default().trim().to_owned())
    }

    /// A key typed where a terminal is shown. Goes to the program at once, without
    /// waiting for Scheme, unless it is the escape key or follows it, which the
    /// keymaps are left to read. Returns whether it was taken.
    pub(super) fn terminal_key(
        &mut self,
        session: SessionId,
        key: crate::Key,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let Some(state) = self.sessions.get(&session) else {
            return false;
        };
        let buffer = state.window.buffer;
        let live = self
            .processes
            .get(&buffer)
            .is_some_and(|running| running.terminal.is_some() && !running.ended);
        let escape = key.to_string() == TERMINAL_ESCAPE;
        if !live || escape || !state.pending.is_empty() {
            return false;
        }
        effects.push(Effect::Terminal(TerminalJob::Key { buffer, key }));
        true
    }

    /// Tells each terminal the size of the window that shows it, when that changed.
    pub(super) fn sync_terminal_sizes(&mut self, effects: &mut Vec<Effect>) {
        let mut sizes: Vec<(BufferId, u16, u16)> = Vec::new();
        for state in self.sessions.values() {
            let window = &state.window;
            if window.columns == 0 || sizes.iter().any(|(buffer, ..)| *buffer == window.buffer) {
                continue;
            }
            let (cols, rows) = (window.columns.clamp(1, 1000), window.rows.clamp(1, 1000));
            sizes.push((window.buffer, cols as u16, rows as u16));
        }
        for (buffer, cols, rows) in sizes {
            let Some(running) = self.processes.get_mut(&buffer) else {
                continue;
            };
            if running.terminal.is_some() && running.terminal != Some((cols, rows)) {
                running.terminal = Some((cols, rows));
                effects.push(Effect::Terminal(TerminalJob::Resize { buffer, cols, rows }));
            }
        }
    }

    /// A program on a terminal started listening on a port: asks what to do about it.
    pub(super) fn terminal_port(&mut self, buffer: BufferId, port: u16, effects: &mut Vec<Effect>) {
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        let name = open.name.clone();
        let sessions: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| state.window.buffer == buffer)
            .map(|(&id, _)| id)
            .collect();
        for session in sessions {
            let text = format!(
                "{name} listens on port {port}: {TERMINAL_ESCAPE} 1 opens it in the embedded browser, 2 in the external one, 3 not at all"
            );
            effects.push(Effect::Message { session, text });
        }
    }
}
