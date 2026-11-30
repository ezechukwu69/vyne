# 0026: Processes write into buffers, and the server paces them

Date: 2026-11-30. Status: accepted.

## Context

Compilation mode needs programs run with streamed output, colours, errors to go to, and a
program that prints heavily must neither hold up typing nor outlive being killed, with
its children. Scripts are to compose Rust functions, and what is critical is to be Rust.

## Options

- **Hand each part of the output to Scheme**, which writes the buffer: the most a script
  can do with it, and every part waits for the one script thread, which commands need.
- **Have Rust write the output into a buffer**, and tell a script that it ended, or that
  there is more: the heavy work never reaches Scheme.

## Decision

The second. The server runs each program in a process group, reads its colour codes off
the core thread and hands over one part at a time, waiting for it to be taken. The core
writes the buffer. Compilation mode, its patterns and its commands are Scheme.

## Consequences

- A program that floods is slowed to the pace Vyne shows it at, a few megabytes a
  second, rather than having output dropped or memory grow.
- Programs end with the server. There is no way yet to type to one, which a shell or a
  debugger would need.
- A script that wants the text reads the buffer, which holds only the last of it.
