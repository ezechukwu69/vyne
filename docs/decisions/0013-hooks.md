# 0013: Hooks the editor runs by itself

Date: 2026-11-29. Status: accepted.

The owner asked that hooks be designed to be triggered automatically, not only by code
that runs them.

## Decision

- **The core fires hooks.** It sees every change of state, so it notes what happened and
  has the hooks run. `run-hooks!` is only for hooks a user invents.
- **One table** (`HOOKS` in `vyne-core/src/modes.rs`) names the hooks there are besides
  those of modes. Tests hold the documentation and the promised interface to it.
- **Every mode** has `<mode>-hook` on coming into it and `<mode>-exit-hook` on leaving,
  major, minor and [input modes](../features/modes.md#input-modes) alike.
- **A hook is a procedure of `cx`.** What it is about is read with `(hook-data cx)`, a
  list of strings, so that a hook with more to say needs no new signature.
- **Nothing is run for a hook nobody added to.** The core knows which names scripts have
  added to.
- **Delivery depends on how often the event happens.**

| Class | Events | When it runs |
|---|---|---|
| Before saving | `before-save-hook` | Between the command and the write |
| In an input mode | Coming into a prompt, search or argument | At once, in it |
| When free | The rest that exist | Once the session runs nothing and is between key sequences, outside prompts and searches |
| When free, from outside | `directory-changed-hook`, in a session that shows the buffer | As when free; it does not count towards the limit on loops |
| Beside typing | `text-changed-hook`, `cursor-moved-hook`, `post-command-hook`, `idle-hook` | [On a thread of its own](#hooks-that-follow-typing) |

The first three classes hold the session's input until the hook is done, as a command does. That
suits what a person does a few times a minute.

- **Loops end.** A hook may set off another, such as one that switches buffers from
  `buffer-switched-hook`. After 16 runs of hooks with no input from the user between them,
  the session says so, drops what is due and runs no more until the user does something.

## Hooks that follow typing

They must not be built on the classes above: every key would wait for Scheme, against
[decision 0009](0009-features-in-scheme.md). What they need:

1. Events gathered by hook and buffer, so that a burst of keys is one run.
2. A run beside typing, as [tasks](0011-tasks.md) are, over a snapshot.
3. Its edits applied against the version it read, and dropped if the text moved on.
4. No change event for the edits such a hook made itself.
5. A hook that keeps failing or running long switched off, with one message.

### As built

- Four hooks. `post-command-hook` was added later on 2026-11-29. It runs beside typing as
  the others do, so a burst of commands is one run, told the last command's name. It
  cannot stand between a command and the next, as Emacs's does.
- At most one run of a hook for a session, and one owed. A run is a task with a command's
  context over a snapshot; the core applies its edits and messages in Rust, so the session
  never counts as running a script (`vyne-core/src/editor/beside.rs`).
- Edits to text that has moved on are dropped rather than rebased.
- The server calls it a pause after 500 ms with nothing from any client, stops a run after
  2 s, and the core turns a hook off after three failed runs in a row.
- The hooks share the three threads that run tasks, so hung hooks hold up tasks until they
  are stopped.
- Typing beside them was [timed](0009-features-in-scheme.md#latency): within the budget at
  the 99th percentile, with rare waits of half a second when each run made cyclic garbage.
