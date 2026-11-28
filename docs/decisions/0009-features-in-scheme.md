# 0009: Features are written in Scheme

Date: 2026-11-28. Status: the boundary is accepted (required by the project owner); how
commands run is a design to be proven in M1. Supersedes the parts of
[0008](0008-command-registry.md) that make commands Rust functions.

## Requirement

> Features and modes should not be written in Rust where possible, such that the core is
> the editor and rendering while Lisp does the rest for actual logic and laying out the
> UI. Helpers can be written in Rust to be called by Lisp.

## Boundary

| Rust | Scheme |
|---|---|
| Text, buffers, transactions and undo | Commands |
| Selections, sessions and window state as plain data | Modes |
| Key sequences and keymap lookup | Which keys are bound in which keymap |
| Running scripts, interrupting them and replaying their results | Prompts and the minibuffer, incremental search, the message area |
| Protocol, server, worker pool and file IO | Layout of the mode line, status line, tab line, panels and menus |
| Helpers: searching, listing files, parsing, calling programs | Deciding what to do with what a helper returns |
| Drawing text windows and interface elements in each client | The default theme |

- A new feature starts in Scheme. When it needs something Rust must do, add a helper that
  does one general job, and keep the decisions in Scheme.
- A feature or part of one stays in Rust only if Scheme cannot do it, if measurements
  show Scheme misses the performance budget, or as a key-press helper (below). Record
  each such exception here, with numbers once measured. A Rust helper for a hot path
  stays a named function that users can replace.
- Every function Scheme can call, written in either language, has a description, a
  category and an example usage, and appears in the generated function reference and
  in help.

## Key presses

Required by the project owner: **"use best effort for key press"**, given in answer to
the question of Scheme's memory pauses delaying typing. Vyne reads this as: do what can
be done to keep key presses fast, and promise no worst case. The design is to be proven:

- A key may be bound to a Rust helper, such as inserting text, moving or deleting. The
  core runs it itself, without waiting for Scheme, unless Scheme has replaced that
  command or attached a step that must finish before the next key.
- Steps that may arrive late, such as highlighting or completion popups, do not hold up
  keys. A step that changes the text where the user types cannot be late.
- Scheme describes the layout of status lines and panels; Rust fills in values that
  change with typing, so showing a typed character need not call Scheme.
- A key typed while a Scheme command is running waits, so that keys stay in order.

This does not protect against everything: a mode that must run on every key brings the
delay back for its buffers, and a crash inside the Scheme runtime would still end the
server.

## How commands run (to be proven)

The core thread must never run Scheme ([plan](../../PLAN.md), section 1.3), so the
following. This is built and tested in the [core](../features/state-machine.md#script-commands)
and the [runtime](../features/scheme-runtime.md#running-commands), and run by the
[server](../features/server.md).

1. A key resolves to a command name in the core. Unless a helper runs it (above), the
   core asks the script host to run it, handing over a snapshot of what it works on.
2. Scheme reads the snapshot and calls helpers, which build a list of changes. The
   outcome returns to the core as an event, tagged with the buffer version it was made
   against, and is rebased or rejected like any transaction.
3. A session's later keys wait until its command has finished, so they see its changes,
   including changed keymaps.
4. `C-g` and interrupting a script are handled by the core, since Scheme may be stuck.
5. A script cannot name an author: an outcome has none, and the core takes it from the
   call it asked for. The context a command is given is made for that call and stops
   working when the command returns.
6. Rust keeps no Scheme values, only plain data, so nothing needs rooting
   ([0001](0001-scheme-runtime.md), rule 8). Anything that must hold a Scheme value
   follows that rule.
7. Because results are events, replaying a log of events still gives the same state,
   without running any Scheme.

## Consequences

- The Scheme runtime moves from M2 to the start of M1, with the patched `steel-core`
  that decision 0001 requires.
- Vyne's commands and keys are declared in Scheme (`commands.scm`). Twelve, those of
  typing, moving and deleting, run Rust helpers: the key-press exception above. With
  them stays the column that vertical movement aims for, which a script command cannot
  set. Undo, redo, save, quit and disconnect are written in Scheme and so can be
  delayed as any Scheme command can. The latency of both kinds is not yet measured.
- Also in Rust, for the same reason: keeping the cursor in view, which follows every
  command.
- Keys that run Scheme can be delayed by a garbage collection. Decision 0001 measured
  pauses up to 1.3 s under synthetic cyclic garbage, and at most 10 ms in the same test
  without it. Key-press latency must be measured, both through helpers and through
  Scheme, before M1's key handling counts as done.
- The bugs and risks of Steel recorded in 0001 now affect basic editing.
