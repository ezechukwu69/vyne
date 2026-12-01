# Processes and compilation

Programs run with their output in a buffer. What it does for the user is in [the user
page](../site/processes.md); why it is built so is
[decision 0026](../decisions/0026-processes.md).

## The parts

- A script asks with `start-process!`, `start-process-with-input!`, `send-to-process!`,
  `end-process-input!`, `signal-process!` or `kill-process!` (`Action::StartProcess`,
  `Action::WriteProcess`, `Action::SignalProcess`). They happen as the command ends,
  after any text it set, so that a command can head the output. Input is sent after
  programs are started, so one command can start a program and give it all it reads.
- `vyne-core/src/editor/processes.rs` keeps, for each buffer with a process, its number,
  the session that asked and the command to tell. It emits `Effect::Process`
  (`ProcessJob`), writes `Event::ProcessOutput` and `Event::ProcessEnded` into the
  buffer, and ignores those of a number that another has since taken the buffer from.
- `vyne-server/src/processes.rs` runs them.
- `vyne-core/src/ansi.rs` reads what they print into text and faces.
- `vyne-script/src/compile.scm` is compilation mode, written with those functions and
  `regexp-lines`, which finds the lines that some patterns fit.
- Places are highlighted by font lock rules that `define-error-pattern!` adds, in the
  face `compile-place`. The graphical client sends a click on that face as it does one
  on a code lens, and `%line-clicks` gives it to compilation mode.

## Running

Each program is started in a process group of its own, with nothing to read unless it
was started to read input, and one pipe for both of its outputs. A signal goes to the group. Ending one sends `TERM` and
`CONT`, and `KILL` a second later; after three, output still coming from something that
left the group is no longer waited for. A group is not signalled once its leader has
been waited for, as its number may by then be another's. As the server stops, every
group left is killed.

A process has ended once its pipe is closed and it has been waited for. So one that
leaves something behind holding the pipe is still running, and can still be ended.

## Keeping up

One thread reads the pipe into a queue of at most four parts of 64 kilobytes. Another
takes up to 256 kilobytes at a time, reads the colour codes, and hands the editor one
`Event::ProcessOutput`; it waits until the core thread has handled it, then 30
milliseconds, before the next. So at most one part of each process waits for the core, a
program that prints faster waits at its full pipe, and the core has time for its users
between parts.

## Input

A program started to read input has a pipe for it and a thread that writes there, as
one busy printing may not be reading. The core thread hands that thread each text
through a queue of 64 and never waits: when the queue is full the text is dropped and a
line in the buffer says so. Ending the input drops the queue's sender, and the thread
closes the pipe once it has written what it holds. There is no terminal, so a program
that asks for one, or holds its output until it has a screen, does not behave as in a
shell.

## The buffer

It is one only Vyne writes in, and keeps next to no history (`Buffer::keep_little`). Past
`OUTPUT_BYTES` (4 MiB) its start is cut to three quarters of that, at a line. A carriage
return that writes over a line takes the unfinished line away (`Printed::rewind`).
Colours are kept as the faces of text the editor writes, at most 20,000 stretches, the
oldest dropped first. `ansi.rs` gives the sixteen colours `terminal-*` and
`terminal-bright-*` faces and the eight behind text `terminal-on-*` (bright ones as the
plain); a colour by number or by its parts takes the nearest of xterm's sixteen.

## Compilations

`compile.scm` keeps each compilation by its buffer in `%compilations`: the line shown,
the directory, the program if no shell reads it, and whether it reads input. A new one
goes to the first of `*compilation*`, `*2 compilation*`… in which
`process-running?` (`BufferState::running`) is false, unless it is asked for from one's
output. `%compile-last` is the one `next-error` and the others act on from elsewhere.
The mode and the display rule match names ending in `compilation*`. Places get the
directory `make` entered, from a second `regexp-lines` pass over its `Entering` and
`Leaving` lines, kept as a stack.

## Telling a script

The command named is run with `command-data` once its session is free, as a language
server's answer is. Output not yet told of is told once, however many parts came. The end
replaces it.

## Limits

- Input is a pipe, not a terminal.
- A script is not handed the output; it reads the buffer.
- Each program takes two threads, and one more if it reads input.
- `regexp-lines` reads the whole output twice each time an error is gone to.
