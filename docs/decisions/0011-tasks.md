# 0011: Tasks, Scheme that runs beside commands

Date: 2026-11-29. Status: accepted for a first slice, with the risks below for the
project owner to review.

## Context

The plan asks for asynchronous tasks and cancellation from Scheme. Commands run one at a
time on the script thread, so long work there holds up every other command in Scheme.
[Decision 0001](0001-scheme-runtime.md) chose one engine shared by Scheme threads,
patched Steel to make that safe, and set rules for the host. Until now Vyne has started
no second thread.

## Decision

- **A fixed pool of three workers,** started from Scheme with `spawn-native-thread`
  (rule 4) when the first task is started. Who starts no task runs no second thread.
  Three is the most the [heap soak](../../crates/vyne-script/tests/soak.rs) has covered.
- **A task is a procedure of no arguments.** It returns a string, a list of strings or
  nothing. It is given no command context: what it needs, the command that starts it
  reads first and the procedure closes over.
- **The result goes to a command,** named when the task is started, which gets the
  strings from `command-data`. The event that carries it to the core names the session,
  the command and the strings, so it does not matter whether it overtakes the outcome of
  the command that started the task.
- **Rust keeps no Scheme value.** Procedures and thread handles stay in Scheme tables;
  Rust keeps numbers, names and results, so rule 8 does not come up.
- **The queue is in Rust.** A worker waits for the number of its next task inside a Rust
  function. Steel lets a collection go ahead while a thread is in one, and no Scheme
  value is locked while it waits.
- **Cancelling** takes a task off the queue, or marks its worker as finished with and
  interrupts it (`thread-interrupt`, rule 5). A marked worker is given no further task,
  so an interrupt that arrives after its task has ended cannot hit another. A new worker
  takes its place.
- **A worker that dies,** as from a panic in Steel, is noticed when a task is next
  started or cancelled. Its task is reported failed and another worker is started
  (rule 6). This needs a fifth patch to Steel: [see below](#a-panic-on-a-task-thread).
- **A result waits until its session is free:** no command running, no prompt, search or
  menu open and no key sequence half typed. The command that receives it may change
  text and show a buffer, but never takes the keyboard: it may not ask, open a menu,
  open a file, move between windows or run another command.

## Consequences

- Users' code can crash the editor in new ways: decision 0001 records five threading
  bugs found in Steel, and there may be more.
- A collection stops every Scheme thread. A task that makes much cyclic garbage can
  hold a command in Scheme up for as long as a collection takes, which reached 1.3 s in
  the spike. Keys that run Rust helpers, typing among them, do not wait.
- Only Scheme code is interrupted. A task inside a long Rust function stops when it
  returns.
- A task shares every definition with commands. One that changes a variable commands
  read can interleave with them; Vyne gives no locks for this yet.

## A panic on a task thread

The first tests of tasks failed now and then, 4 times in 200 runs, three of them with a
segmentation fault. Only a panic on a task's thread did it: the other tests passed 420
runs. The same failures came without any code of tasks, from plain Steel with a second
thread that panics while the first assigns globals.

Steel lets other threads read a thread's state while it is inside a native function, by
publishing a pointer to it, and a panic skipped the line that takes the pointer back. A
collection or an assignment on another thread could then follow it into a thread that had
ended. `steel-core-0.8.3-safepoint-panic.patch` catches the panic there, takes the
pointer back as a return does, and goes on unwinding.

Measured on 2026-11-29 with builds without and with the patch run by turns, on one Apple
M2 laptop under added load:

| Test | Without the patch | With it |
|---|---|---|
| A task that panics | 15 of 1,010 failed: 5 segmentation faults, 7 traps, 3 hangs | 0 of 1,010 |
| Plain Steel | 15 of 1,276 failed: 3 segmentation faults, 9 traps, 1 hang, 2 broken globals | 0 of 1,276 |

A loop of 5,000,000 calls of two native functions took 495 to 517 ms without the patch
and 484 to 505 ms with it, over seven runs each, so the cost is within the variation.

This shows the failures that were seen are gone from these tests. It does not show that a
panic is harmless everywhere in Steel.

## Not in this slice

Progress reports and partial results (candidate sources for prompts came later the same
day, on these threads: [how](../features/prompts.md#sources)); tasks that read buffers as
they change; a list of tasks for users; processes
and network access.

## Alternatives

- **A thread for each task:** simpler, but the soak says nothing about many threads, or
  about threads that come and go.
- **Slicing tasks on the script thread:** no new threads, but Steel gives no way to
  suspend and resume a running procedure from outside, and a slice that does not yield
  would hold up commands.
- **A second engine:** definitions would not be shared, which the owner requires.
