//! The programs scripts have running, whose output the editor writes into buffers of
//! their own. The server runs them: see `docs/features/processes.md`.

use std::path::PathBuf;

use super::{Asked, Editor, Effect, SessionId};
use crate::BufferId;
use crate::ansi::Printed;
use crate::terminal::KeyPress;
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
    Key {
        buffer: BufferId,
        key: crate::Key,
        press: KeyPress,
    },
    /// Text for the program to read as it is, as a paste if it asked for pastes.
    Paste {
        buffer: BufferId,
        text: String,
    },
    /// Text an input method made, which the program reads as typed.
    Type {
        buffer: BufferId,
        text: String,
    },
    Resize {
        buffer: BufferId,
        cols: u16,
        rows: u16,
    },
    Signal {
        buffer: BufferId,
        name: String,
    },
    Kill {
        buffer: BufferId,
    },
    /// Scroll the view of the terminal back (positive) or forward (negative) by rows,
    /// or to either end with `isize::MAX` and `isize::MIN`.
    Scroll {
        buffer: BufferId,
        rows: isize,
    },
    /// Scroll the view to the previous or the next shell prompt.
    Prompt {
        buffer: BufferId,
        forward: bool,
    },
    /// A move in copy mode.
    Copy {
        buffer: BufferId,
        step: CopyStep,
    },
    /// A click at a place in the terminal: sent to the program if it asked for the
    /// mouse, else it opens a link that is there.
    Click {
        buffer: BufferId,
        col: u16,
        row: u16,
    },
    /// What the mouse did after a click, sent to the program if it asked for it.
    Mouse {
        buffer: BufferId,
        col: u16,
        row: u16,
        action: crate::terminal::MouseMove,
    },
}

/// What a key does in a terminal's copy mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyStep {
    /// Copy mode begins, with the cursor where the program's is.
    Start,
    /// The copy cursor moves this many times (once for 0), taking the view with it into
    /// the scrollback where it leaves it.
    Go(crate::terminal::copy::Motion, usize),
    /// Starts a selection of this kind at the cursor, changes the kind of the one there
    /// is, or ends it if it is of this kind.
    Select(crate::terminal::copy::Kind),
    /// Takes the selection off.
    Cancel,
    /// Moves to the next place the text is, forward or back.
    Search { text: String, forward: bool },
    /// Moves to the next place of the last search, or the other way if true.
    Again(bool),
    /// Copies the selection, or the row the copy cursor is on.
    Yank,
    /// Leaves copy mode, and the view returns to the live screen.
    Leave,
}

/// What has been typed of a command in copy mode that is not yet a step.
#[derive(Debug, Default)]
pub(super) struct CopyKeys {
    /// The count typed, 0 for none.
    count: usize,
    /// A `g` was typed, for `gg`.
    g: bool,
    /// A `[` or a `]` was typed, for `[[` and `]]`.
    bracket: Option<char>,
    selecting: Option<crate::terminal::copy::Kind>,
    /// The search being typed: forward or not, and its text.
    prompt: Option<(bool, String)>,
}

/// What copy mode says on entering it.
const COPY_HELP: &str = "Copy mode: hjkl w b e 0 ^ $ gg G H M L C-u C-d move, v V select, y copies, / ? n N search, q leaves";

/// The size a terminal has until its window says what fits.
pub const TERMINAL_SIZE: (u16, u16) = (80, 24);
/// The key that makes the next one an editor key, in a terminal.
pub const TERMINAL_ESCAPE: &str = "C-]";
/// The first word of a terminal's command that attaches to a board agent's host (M55), as
/// `board_host::ATTACH` says; the server makes such a terminal, and `C-] k` there asks first.
pub const AGENT_RUN: &str = "@agent-run";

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

    /// The line a terminal shows under its last screen and the chip in its status line,
    /// and whether the program succeeded.
    fn exit_of(&self) -> (String, String, bool) {
        match self {
            Self::Exited(code) => (
                format!("Process exited {code}"),
                format!("exited {code}"),
                *code == 0,
            ),
            Self::Signalled(signal) => (
                format!("Process ended by signal {signal}"),
                format!("signal {signal}"),
                false,
            ),
            Self::Failed(why) => (format!("Process failed: {why}"), "failed".to_owned(), false),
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
    /// Whether its keys move the view and copy, in place of going to the program.
    pub(super) copying: bool,
    copy_keys: CopyKeys,
    /// The ports it was found listening on that the user has not answered for, the
    /// oldest first.
    pub(super) ports: std::collections::VecDeque<u16>,
    /// What a terminal runs, kept so that `r` can run it again once it has ended.
    rerun: Option<Program>,
    /// How an ended terminal's program ended: the line drawn under its screen, the word
    /// of the status line's chip, and whether it was a success.
    exit: Option<(String, String, bool)>,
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
        let rerun = program.terminal.then(|| program.clone());
        let running = Running {
            process,
            session,
            then: program.then,
            follow: program.follow,
            input: program.input,
            ended: false,
            told: None,
            terminal: program.terminal.then_some(TERMINAL_SIZE),
            copying: false,
            copy_keys: CopyKeys::default(),
            ports: std::collections::VecDeque::new(),
            rerun,
            exit: None,
        };
        self.processes.insert(buffer, running);
        if program.terminal {
            let (cols, rows) = TERMINAL_SIZE;
            let (command, directory) = (program.command, program.directory);
            let job = TerminalJob::Start {
                buffer,
                process,
                command,
                directory,
                cols,
                rows,
            };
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

    /// Scrolls the terminal in the buffer of a name to the previous or the next shell
    /// prompt.
    pub(super) fn terminal_prompt(
        &mut self,
        name: &str,
        forward: bool,
        effects: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let found = self.buffers.iter().find(|(_, open)| open.name == name);
        let buffer = found.map(|(&id, _)| id).filter(|id| self.is_terminal(*id));
        let buffer = buffer.ok_or_else(|| format!("{name} is not a terminal"))?;
        effects.push(Effect::Terminal(TerminalJob::Prompt { buffer, forward }));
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
            // The screen shows what the program makes of it, so there is no echo: in a
            // terminal, `echo` has it typed as keys rather than pasted.
            let job = if echo {
                TerminalJob::Type { buffer, text }
            } else {
                TerminalJob::Paste { buffer, text }
            };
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
        running.exit = running.terminal.map(|_| end.exit_of());
        // A terminal stays, ended, so that its last screen says how it ended.
        if running.then.is_empty() {
            if running.terminal.is_none() {
                self.processes.remove(&buffer);
            }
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
        self.processes
            .get(&buffer)
            .is_some_and(|running| running.terminal.is_some())
    }

    /// The size of the terminal in this buffer, in columns and rows, and whether its
    /// program has ended.
    #[must_use]
    pub fn terminal_state(&self, buffer: BufferId) -> Option<((u16, u16), bool)> {
        let running = self.processes.get(&buffer)?;
        Some((running.terminal?, running.ended))
    }

    /// How a terminal's program ended, once it has: the line left under its last screen,
    /// the word of the chip in its status line, and whether it succeeded.
    #[must_use]
    pub fn terminal_exit(&self, buffer: BufferId) -> Option<&(String, String, bool)> {
        self.processes.get(&buffer)?.exit.as_ref()
    }

    /// A key typed where a terminal is shown. Goes to the program at once, without
    /// waiting for Scheme, unless it is the escape key or follows it. The escape key
    /// makes the next key an editor key, with a few of Vyne's own: the escape key again
    /// sends it on, `[` starts copy mode, `1` to `3` answer the question of a port,
    /// A key came up in a terminal, which only its program hears of.
    pub(super) fn terminal_release(
        &mut self,
        session: SessionId,
        key: crate::Key,
        press: KeyPress,
        effects: &mut Vec<Effect>,
    ) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let buffer = state.window.buffer;
        if self
            .processes
            .get(&buffer)
            .is_some_and(|r| r.terminal.is_some() && !r.copying && !r.ended)
        {
            effects.push(Effect::Terminal(TerminalJob::Key { buffer, key, press }));
        }
    }

    /// `k` ends the program, `C-y` pastes the latest kill. Returns whether it was taken.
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
        let Some(running) = self.processes.get(&buffer).filter(|r| r.terminal.is_some()) else {
            return false;
        };
        let name = key.to_string();
        let press = self.key_press;
        if running.copying {
            return self.copy_key(session, buffer, &name, effects);
        }
        if running.ended {
            // The line under the last screen says q closes it and r runs it again.
            if !state.pending.is_empty() {
                return false;
            }
            match name.as_str() {
                "q" => self.run(session, "kill-buffer", Asked::Nothing, effects),
                "r" => {
                    let program = running.rerun.clone().expect("a terminal keeps its program");
                    if let Err(text) = self.start_process(session, program, effects) {
                        effects.push(Effect::Message { session, text });
                    }
                }
                _ => return false,
            }
            return true;
        }
        let escape: crate::Key = TERMINAL_ESCAPE.parse().expect("the escape key is a key");
        let state = self.sessions.get_mut(&session).expect("it was there");
        if state.pending.as_slice() == [escape] {
            state.pending.clear();
            match name.as_str() {
                TERMINAL_ESCAPE => {
                    effects.push(Effect::Terminal(TerminalJob::Key { buffer, key, press }))
                }
                "[" => {
                    let running = self.processes.get_mut(&buffer).expect("it runs");
                    running.copying = true;
                    running.copy_keys = CopyKeys::default();
                    effects.push(Effect::Terminal(TerminalJob::Copy {
                        buffer,
                        step: CopyStep::Start,
                    }));
                    let text = COPY_HELP.to_owned();
                    effects.push(Effect::Message { session, text });
                }
                // An agent's terminal (M55) asks before its agent is stopped.
                "k" if self.processes[&buffer]
                    .rerun
                    .as_ref()
                    .is_some_and(|program| {
                        program
                            .command
                            .first()
                            .is_some_and(|word| word == AGENT_RUN)
                    }) =>
                {
                    self.run(session, "agent-run-stop", Asked::Nothing, effects);
                }
                "k" => effects.push(Effect::Terminal(TerminalJob::Kill { buffer })),
                "p" | "n" => effects.push(Effect::Terminal(TerminalJob::Prompt {
                    buffer,
                    forward: name == "n",
                })),
                // Scheme's, so that it waits for the clipboard as yank does.
                "C-y" => self.run(session, "terminal-yank", Asked::Nothing, effects),
                "1" | "2" | "3" => self.answer_port(session, buffer, &name, effects),
                // Any other key is an editor key as usual.
                _ => return false,
            }
            return true;
        }
        if key == escape && state.pending.is_empty() {
            state.pending.push(key);
            return true;
        }
        if !state.pending.is_empty() {
            return false;
        }
        effects.push(Effect::Terminal(TerminalJob::Key { buffer, key, press }));
        true
    }

    /// A key typed in a terminal's copy mode. Every key is taken, so that none reaches
    /// the program.
    fn copy_key(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        name: &str,
        effects: &mut Vec<Effect>,
    ) -> bool {
        use crate::terminal::copy::{Kind, Motion};
        let running = self.processes.get_mut(&buffer).expect("it runs");
        let keys = &mut running.copy_keys;
        let mut say = |text: String| effects.push(Effect::Message { session, text });
        let step = if let Some((forward, text)) = keys.prompt.as_mut() {
            let forward = *forward;
            let (mut step, mut done) = (None, false);
            match name {
                "RET" => {
                    done = true;
                    if !text.is_empty() {
                        step = Some(CopyStep::Search {
                            text: std::mem::take(text),
                            forward,
                        });
                    }
                }
                "ESC" | "C-g" | TERMINAL_ESCAPE => done = true,
                "DEL" | "<backspace>" => {
                    text.pop();
                }
                "SPC" => text.push(' '),
                one if one.chars().count() == 1 => text.push_str(one),
                _ => {}
            }
            if done {
                say(String::new());
            } else {
                say(format!("{}{text}", if forward { '/' } else { '?' }));
            }
            if done {
                keys.prompt = None;
            }
            step
        } else {
            if let [digit @ '0'..='9'] = name.chars().collect::<Vec<_>>().as_slice()
                && (*digit != '0' || keys.count > 0)
            {
                keys.count = (keys.count * 10 + *digit as usize - '0' as usize).min(9999);
                return true;
            }
            let count = std::mem::take(&mut keys.count);
            let g = std::mem::take(&mut keys.g);
            let bracket = keys.bracket.take();
            let go = |motion| Some(CopyStep::Go(motion, count));
            let step = match name {
                "g" if g => go(Motion::Top),
                "g" => {
                    keys.g = true;
                    keys.count = count;
                    None
                }
                "[" | "]" if bracket.is_some_and(|one| one.to_string() == name) => {
                    go(if name == "[" {
                        Motion::PrevPrompt
                    } else {
                        Motion::NextPrompt
                    })
                }
                "[" | "]" => {
                    keys.bracket = name.chars().next();
                    keys.count = count;
                    None
                }
                "h" | "<left>" => go(Motion::Left),
                "l" | "<right>" => go(Motion::Right),
                "k" | "<up>" | "C-p" => go(Motion::Up),
                "j" | "<down>" | "C-n" => go(Motion::Down),
                "w" => go(Motion::Word(false)),
                "W" => go(Motion::Word(true)),
                "b" => go(Motion::Back(false)),
                "B" => go(Motion::Back(true)),
                "e" => go(Motion::End(false)),
                "E" => go(Motion::End(true)),
                "0" | "<home>" => go(Motion::LineStart),
                "^" => go(Motion::FirstNonBlank),
                "$" | "<end>" => go(Motion::LineEnd),
                "M-<" => go(Motion::Top),
                "G" | "M->" => go(Motion::Bottom),
                "H" => go(Motion::ViewTop),
                "M" => go(Motion::ViewMiddle),
                "L" => go(Motion::ViewBottom),
                "C-u" => go(Motion::HalfUp),
                "C-d" => go(Motion::HalfDown),
                "C-b" | "<prior>" | "M-v" => go(Motion::PageUp),
                "C-f" | "<next>" | "C-v" => go(Motion::PageDown),
                "v" | "SPC" | "C-SPC" => Some(CopyStep::Select(Kind::Chars)),
                "V" => Some(CopyStep::Select(Kind::Lines)),
                "y" | "M-w" | "RET" => Some(CopyStep::Yank),
                "/" | "?" => {
                    keys.prompt = Some((name == "/", String::new()));
                    say(name.to_owned());
                    None
                }
                "n" => Some(CopyStep::Again(false)),
                "N" => Some(CopyStep::Again(true)),
                "ESC" if keys.selecting.is_some() => Some(CopyStep::Cancel),
                "q" | "C-g" | TERMINAL_ESCAPE | "ESC" => Some(CopyStep::Leave),
                _ => None,
            };
            match &step {
                Some(CopyStep::Select(kind)) => {
                    keys.selecting = (keys.selecting != Some(*kind)).then_some(*kind);
                }
                Some(CopyStep::Cancel | CopyStep::Yank | CopyStep::Leave) => keys.selecting = None,
                _ => {}
            }
            step
        };
        if let Some(step) = step {
            let leave = matches!(step, CopyStep::Leave);
            effects.push(Effect::Terminal(TerminalJob::Copy { buffer, step }));
            if leave {
                running.copying = false;
            }
        }
        true
    }

    /// The wheel over a window: scrolls the view of a terminal, if that is what it
    /// shows. Returns whether it did.
    pub(super) fn terminal_scroll(
        &mut self,
        session: SessionId,
        window: Option<super::WindowId>,
        lines: i64,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let mut buffer = None;
        let mut seen = |editor: &mut Self| {
            buffer = editor
                .sessions
                .get(&session)
                .map(|state| state.window.buffer)
        };
        match window {
            Some(id) => self.in_window(session, id, seen),
            None => seen(self),
        }
        let Some(buffer) = buffer.filter(|buffer| self.is_terminal(*buffer)) else {
            return false;
        };
        // The wheel down moves the text up, which is forward in time.
        let rows = -(lines.clamp(-1000, 1000) as isize);
        let mut step = |rows| effects.push(Effect::Terminal(TerminalJob::Scroll { buffer, rows }));
        match self
            .processes
            .get(&buffer)
            .is_some_and(|running| running.copying)
        {
            true => effects.push(Effect::Terminal(TerminalJob::Copy {
                buffer,
                step: CopyStep::Go(
                    if rows > 0 {
                        crate::terminal::copy::Motion::Up
                    } else {
                        crate::terminal::copy::Motion::Down
                    },
                    rows.unsigned_abs(),
                ),
            })),
            false => step(rows),
        }
        true
    }

    /// A click in the window with the focus, at a row and column of cells.
    pub(super) fn terminal_click(
        &mut self,
        session: SessionId,
        row: u64,
        col: u64,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let Some(buffer) = self.sessions.get(&session).map(|state| state.window.buffer) else {
            return false;
        };
        if !self.is_terminal(buffer) {
            return false;
        }
        let (col, row) = (col.min(1000) as u16, row.min(1000) as u16);
        effects.push(Effect::Terminal(TerminalJob::Click { buffer, col, row }));
        true
    }

    /// What the mouse did in a terminal window of a session, after a click in it.
    pub(super) fn terminal_mouse(
        &mut self,
        session: SessionId,
        window: crate::WindowId,
        (row, col): (u64, u64),
        action: crate::terminal::MouseMove,
        effects: &mut Vec<Effect>,
    ) {
        let shown = self
            .sessions
            .get(&session)
            .filter(|state| state.window.id == window);
        let Some(buffer) = shown.map(|state| state.window.buffer) else {
            return;
        };
        if self.is_terminal(buffer) {
            let (col, row) = (col.min(1000) as u16, row.min(1000) as u16);
            effects.push(Effect::Terminal(TerminalJob::Mouse {
                buffer,
                col,
                row,
                action,
            }));
        }
    }

    /// The user answered the oldest question about a port a program listens on.
    fn answer_port(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        answer: &str,
        effects: &mut Vec<Effect>,
    ) {
        let Some(port) = self
            .processes
            .get_mut(&buffer)
            .and_then(|running| running.ports.pop_front())
        else {
            effects.push(Effect::Message {
                session,
                text: "No port is waiting for an answer".to_owned(),
            });
            return;
        };
        let command = match answer {
            "1" => "terminal-port-embedded",
            "2" => "terminal-port-external",
            _ => return,
        };
        self.run(session, command, Asked::About(&[port.to_string()]), effects);
    }

    /// What copy mode copied: it is kept and put on the clipboard of the sessions that
    /// show the terminal, and copy mode ends.
    pub(super) fn terminal_copied(
        &mut self,
        buffer: BufferId,
        text: String,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(running) = self.processes.get_mut(&buffer) {
            running.copying = false;
        }
        let sessions: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| state.window.buffer == buffer)
            .map(|(&id, _)| id)
            .collect();
        for session in sessions {
            if let Some(state) = self.sessions.get_mut(&session) {
                state.kills.push(vec![text.clone()], crate::Join::New);
            }
            effects.push(Effect::SetClipboard {
                session,
                text: text.clone(),
            });
            effects.push(Effect::Message {
                session,
                text: "Copied".to_owned(),
            });
        }
    }

    /// A link was clicked in a terminal: asks where to open it.
    pub(super) fn terminal_link(
        &mut self,
        buffer: BufferId,
        url: String,
        effects: &mut Vec<Effect>,
    ) {
        let sessions: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| state.window.buffer == buffer)
            .map(|(&id, _)| id)
            .collect();
        for session in sessions {
            self.run(
                session,
                "terminal-open-link",
                Asked::About(std::slice::from_ref(&url)),
                effects,
            );
        }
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
        if let Some(running) = self.processes.get_mut(&buffer) {
            running.ports.push_back(port);
        }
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
