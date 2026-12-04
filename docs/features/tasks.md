# Tasks

For users, see [work beside the editor](../site/tasks.md). The design and its risks are in
[decision 0011](../decisions/0011-tasks.md).

**State:** a first slice. Scheme procedures run on three threads of the one engine, give
text to a command, and can be listed and cancelled. [Prompt sources](prompts.md#sources)
run on the same threads, and are not listed. There are no progress reports and no
processes.

## Parts

| Part | Where |
|---|---|
| Numbers, names, the queue and the functions behind the Scheme ones | `vyne-script/src/tasks.rs` |
| The threads, the procedures, `start-task!` and `cancel-task!` | `vyne-script/src/tasks.scm` |
| Holding a result and running its command | `vyne-core/src/editor.rs` |
| Tests | `vyne-script/tests/tasks.rs`, and one in `tests/host.rs` |

## From start to result

1. `start-task!` runs in a command. Rust gives the task a number; Scheme keeps the
   procedure under it, then queues the number and starts any missing worker.
2. A worker waits in `%task-next!`, takes a number, runs the procedure and passes what it
   came to back. An error is caught there and passed back as text.
3. Rust reports `Event::TaskFinished`. The callback that reports to the server is
   therefore also called on task threads, and must only queue.
4. The core says a failure at once. A result waits in the session until it is free, then
   its command is run with the strings as its data.

While that command's outcome is taken in, the core refuses actions that would take the
keyboard, once, with a message, and shows buffers by the
[display rules](display-rules.md) without moving the focus.

## What to keep to

- Only commands change the two tables in `tasks.scm`, which workers read. That is why
  starting and cancelling take a context.
- Rust keeps no Scheme value.
- A worker that Rust has marked is given no more tasks, so an interrupt that arrives late
  cannot hit another.
- A dead worker is looked for only when a task is started or cancelled. Until then its
  task shows as running.
- A panic that replaces the engine fails every task.

## Testing

`tests/tasks.rs` covers results, failures, cancelling loops that never end, results that
wait, refused actions, and tasks that make cyclic garbage and check their data while
commands define globals. For a longer run of the last:

```sh
VYNE_SOAK_SECONDS=600 cargo test -p vyne-script --test all tasks::tasks_keep -- --nocapture
```
