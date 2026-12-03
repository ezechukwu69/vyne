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

The project owner added on 2026-11-29: a feature that could be a package is written in
Scheme first. Where it is critical, for speed or for the safety of the user's data, Rust
holds the logic underneath and offers it as functions, which Scheme puts together into
the feature.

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
- Vyne's commands and keys are declared in Scheme (`commands.scm`). Those of typing,
  moving, deleting and answering a prompt run Rust helpers: the key-press exception above.
  With them stays the column that vertical movement aims for, which a script command cannot
  set. Undo, redo, save, quit and disconnect are written in Scheme and so can be
  delayed as any Scheme command can. Latency of both kinds is [measured below](#latency).
- Also in Rust, for the same reason: keeping the cursor in view, which follows every
  command.
- Also in Rust, being key presses: [indenting](../features/syntax.md#indentation) as
  `RET` and `TAB` do. A step of it that changes the text cannot be late. Where a tree
  is behind a text of up to 256 KB, it is parsed again on the editor's thread, for at
  most 20 ms. A longer text is not ([timed](../features/syntax.md#timing)).
- Also in Rust, being key presses: moving by word and page and inserting a tab. The
  [kill ring](../features/killing.md) is data in the core, and every command using it is
  Scheme.
- Also in Rust: matching and selecting a [prompt's](../features/prompts.md) candidates,
  which follows every key typed in one. Matching 10,000 file names took under 0.5 ms a key
  (release build, Apple M2; measured once, not in CI). The cost of this exception is that
  Scheme cannot yet change how candidates are matched or laid out; M2's completion
  interface has to give it that.
- Also in Rust: the [message area and the messages buffer](../features/state-machine.md#messages).
  Rust helpers raise messages such as `Beginning of buffer` with no Scheme in the path,
  and keeping them must not delay those keys. Scheme says what to show with `message!` and
  decides how the messages buffer is reached.
- Also in Rust: deciding when to keep [recovery copies](../features/recovery.md) of unsaved
  text, which must go on when Scheme is stuck or has failed. The commands that use them are
  in Scheme.
- Also in Rust, for the same reason: [incremental search](../features/search.md). Its state
  machine acts on every key typed in a search. The commands are declared and bound in
  Scheme, which cannot yet change how a search behaves. The matching itself runs off the
  editor's thread; its latency has not been measured on its own.
- Also in Rust, for the safety of the user's files: listing directories and changing
  them for the [directory editor](0014-directory-editor.md). Its commands are in Scheme.
- The owner accepted these exceptions for M1 on 2026-11-28: a command declared and bound
  in Scheme counts as written in Scheme when its behaviour is one of them.
- Keys that run Scheme can be delayed by a garbage collection. Decision 0001 measured
  pauses up to 1.3 s under synthetic cyclic garbage, and at most 10 ms in the same test
  without it.
- The bugs and risks of Steel recorded in 0001 now affect basic editing.

## Latency

Measured on 2026-11-28 at the server of commit `648d0b9`, on one Apple M2 laptop with
16 GB running macOS 26.6, in a release build. The machine was in other use, with a load
average between 3.5 and 10. Nothing has been measured on Linux.

```sh
cargo run --release -p vyne-server --example latency -- <scenario> 60
```

The time is from a client sending a key to its receiving the view that shows the result,
over a pair of connected Unix sockets, in a 10,000-line file with a 50-line window, one
key at a time and 1 ms apart. It leaves out painting, since nothing paints yet. The client
runs in the server's process. The Scheme key does the work of typing a letter in a command
of its own.

| Scenario | Key | Keys | Median | 99% | 99.9% | Longest | Over 16 ms |
|---|---|---|---|---|---|---|---|
| quiet | Rust helper | 9,660 | 1.49 ms | 4.21 ms | 11.70 ms | 15.96 ms | 0 |
| quiet | Scheme | 9,660 | 1.60 ms | 4.60 ms | 11.97 ms | 19.91 ms | 1 |
| quiet, again | Rust helper | 9,360 | 1.59 ms | 4.71 ms | 11.50 ms | 18.18 ms | 1 |
| quiet, again | Scheme | 9,360 | 1.71 ms | 4.86 ms | 11.94 ms | 15.15 ms | 0 |
| stalled | Rust helper | 36,690 | 0.21 ms | 0.31 ms | 2.03 ms | 3.38 ms | 0 |
| acyclic | Rust helper | 17,370 | 0.25 ms | 0.42 ms | 2.11 ms | 3.28 ms | 0 |
| acyclic | Scheme | 17,370 | 0.27 ms | 0.49 ms | 2.15 ms | 5.15 ms | 0 |
| cyclic | Rust helper | 17,100 | 0.25 ms | 1.14 ms | 3.73 ms | 82.69 ms | 3 |
| cyclic | Scheme | 17,100 | 0.27 ms | 1.39 ms | 4.51 ms | 115.59 ms | 1 |
| cyclic, again | Rust helper | 17,100 | 0.25 ms | 1.03 ms | 3.55 ms | 91.57 ms | 4 |
| cyclic, again | Scheme | 17,100 | 0.27 ms | 1.46 ms | 4.44 ms | 134.01 ms | 3 |

- **quiet:** nothing else runs in the server.
- **stalled:** one session waits for a read that never ends, and another for a command
  that never ends. Only helper keys can be measured, since a Scheme key would wait behind
  that command for ever.
- **acyclic**, **cyclic:** a second Scheme thread makes garbage of that kind without
  pause, beside 100,000 live values.

What they show:

- The 99th percentile was within the 16 ms budget everywhere, leaving 11 ms or more for
  painting.
- Cyclic garbage caused rare long delays, up to 134 ms, and the process grew to 3.3 GB.
- **Helper keys were delayed too, up to 92 ms.** They do not wait for Scheme, so something
  else in the process slows them during those collections. Memory allocation, memory
  pressure and the processor being busy are candidates; none has been tested, nor whether
  a client in its own process sees the same.
- At the median a Scheme key cost between 0.02 and 0.12 ms more than a helper key.
- The quiet server answered more slowly than the busy ones. Waking idle threads and
  processor cores is the likely reason, but it has not been tested.
- A script command that never ends delays every other session's Scheme keys for as long
  as it runs. This is not in the table and remains to be solved before M2's background
  scripts.

After M2's modes, hooks and help (2026-11-29), each scenario was run once for 40 s on the
same laptop, at a load average between 4 and 7. A script is now told of every command with
its description, example and keys, 96 of them, and a second Scheme thread stands
for a background script.

| Scenario | Key | Keys | Median | 99% | 99.9% | Longest | Over 16 ms |
|---|---|---|---|---|---|---|---|
| quiet | Rust helper | 6,930 | 0.99 ms | 4.08 ms | 10.84 ms | 16.59 ms | 1 |
| quiet | Scheme | 6,930 | 1.34 ms | 4.82 ms | 10.82 ms | 25.46 ms | 2 |
| acyclic | Rust helper | 11,580 | 0.24 ms | 0.37 ms | 2.14 ms | 4.01 ms | 0 |
| acyclic | Scheme | 11,580 | 0.30 ms | 0.48 ms | 2.16 ms | 5.56 ms | 0 |
| cyclic | Rust helper | 11,400 | 0.25 ms | 0.98 ms | 3.26 ms | 6.55 ms | 0 |
| cyclic | Scheme | 11,400 | 0.30 ms | 1.54 ms | 5.32 ms | 29.15 ms | 1 |

The 99th percentiles are within 0.2 ms of the earlier ones, so what a script is now told
does not show.

The scenario `commands` ran Vyne's heavier commands one after another for 60 s, with
100,000 live values and no second thread, timing the key that makes each do its work:

| Command | Runs | Median | 99% | 99.9% | Longest | Over 16 ms |
|---|---|---|---|---|---|---|
| `M-x`, listing the commands | 16,489 | 0.29 ms | 0.35 ms | 0.64 ms | 6.70 ms | 0 |
| `C-h b`, the page of keys | 16,489 | 0.88 ms | 1.06 ms | 2.84 ms | 10.75 ms | 0 |
| `C-h a`, searching all help | 16,489 | 1.78 ms | 2.14 ms | 3.78 ms | 8.34 ms | 0 |

Any collector pause during these is inside those times, and none took one past the
budget. The pauses were not timed by themselves, and memory was not measured. Run again
after help's pages began to mark links, at a load average near 9, the 99th percentiles
were 0.56 ms, 1.30 ms and 2.43 ms, and the longest 13.7 ms.

With documentation at the cursor, which reads up to 4 KiB before it for each view, `quiet`
and `cyclic` were run again for 40 s each with the cursor at the end of a Scheme file, at a
load average between 3 and 7. The 99th percentiles were 3.72 and 4.65 ms quiet and 1.35
and 1.57 ms beside the cyclic thread (Rust helper, then Scheme). One of 11,250 keys of
that last run took 65 ms; no other took over 16 ms.

After scripts were given the text of every buffer, `commands` was run again for 60 s with
20 more buffers of 10,000 lines open: 99th percentiles of 0.58 ms, 1.30 ms and 2.53 ms,
and none over 16 ms.

After the mark and kill ring were added (2026-11-28), the quiet scenario was run four times
for 60 s on that build and four on the one before, in turn, at a load average between 3 and
7. Medians (1.39–1.67 ms) and 99th percentiles (4.1–5.1 ms) matched. Both builds had keys
over 16 ms: 9 of about 76,000 before, with the longest 25 ms, and 18 of about 77,000 after,
with the longest 78 ms. Whether that difference comes from the change is not known.

After incremental search was added (2026-11-28), six 15 s runs of the quiet scenario on
that build alternated with six on the one before, at a load average between 2 and 4.
Medians (0.66–0.88 ms, helper and Scheme keys) overlapped; of about 39,000 keys to each,
none took over 16 ms on the new build and 3 did on the old. These keys type text: how long
a search itself takes to answer has not been measured.

On 2026-11-29, once there were tasks and hooks that follow typing, `quiet`, `tasks` (three
tasks making cyclic garbage) and `hooks` (`text-changed-hook` and `cursor-moved-hook`, each
run making the same garbage; 7,490 runs) were run once each for 15 s, in turn, at a load
average between 12 and 24 on 8 cores:

| Scenario | Key | Keys | Median | 99% | 99.9% | Longest | Over 16 ms |
|---|---|---|---|---|---|---|---|
| quiet | Rust helper | 3,270 | 0.71 ms | 2.53 ms | 9.82 ms | 12.15 ms | 0 |
| quiet | Scheme | 3,270 | 1.12 ms | 3.93 ms | 9.39 ms | 15.19 ms | 0 |
| tasks | Rust helper | 4,620 | 0.15 ms | 0.33 ms | 1.51 ms | 4.44 ms | 0 |
| tasks | Scheme | 4,620 | 0.25 ms | 1.96 ms | 60.06 ms | 548.60 ms | 10 |
| hooks | Rust helper | 4,650 | 0.15 ms | 0.36 ms | 1.59 ms | 3.47 ms | 0 |
| hooks | Scheme | 4,650 | 0.23 ms | 2.14 ms | 60.31 ms | 514.14 ms | 11 |

The 99th percentile stayed within the budget. About 1 Scheme key in 450 did not, and the
longest waited over half a second: longer than beside the second thread above. Why has not
been tested.

On 2026-12-03, at the server of commit `a87d9c5` (variable font sizes, F1a and F1b), the
scenarios `scaled` and `scaled-off` were run once each for 20 s on the same laptop, at a
load average between 7 and 9, in a release build. They type in a Markdown file of 20,000
lines, a `#` or `##` heading every 10 lines (alternating) and the lines between them of
about 200 characters, wrapped at 80 columns in a 50-row window. Each round types ten
letters, a line break and twenty `C-n`, so that the window scrolls down through the
headings. `scaled` is a client that declares `scaled_faces`, so the server weighs each
line to wrap and fit it and to keep the cursor in sight; `scaled-off` is one that does
not.

| Scenario | Key | Keys | Median | 99% | 99.9% | Longest | Over 16 ms |
|---|---|---|---|---|---|---|---|
| scaled-off | letter | 3,350 | 0.22 ms | 1.12 ms | 72.22 ms | 72.72 ms | 12 |
| scaled-off | `RET` | 335 | 0.54 ms | 0.71 ms | 5.16 ms | 5.16 ms | 0 |
| scaled-off | `C-n` | 6,700 | 0.13 ms | 0.20 ms | 70.85 ms | 76.10 ms | 21 |
| scaled | letter | 2,200 | 0.76 ms | 4.50 ms | 72.30 ms | 74.88 ms | 9 |
| scaled | `RET` | 220 | 1.69 ms | 8.45 ms | 69.28 ms | 69.28 ms | 1 |
| scaled | `C-n` | 4,400 | 0.73 ms | 4.48 ms | 72.28 ms | 82.02 ms | 23 |

With scaled faces a key costs about 0.6 ms more at the median and 3 to 20 times more at
the 99th percentile, which stays within the 16 ms budget (8.5 ms at worst, on a line
break). A profile showed the time in the line weights: each is a query of the syntax tree
for the line (`Editor::line_weight`), made for every line the window shows and again for
those between its top and the cursor, on every key, as the view's own faces are made
once for the whole window. Weighing each line once in a view did not change the times.
The cost was the number of queries, not the work of each: weighing the window's lines
with one query of the syntax tree and of language servers (`Editor::line_weights`), and
weighing only the window's rows of lines before the cursor (a line further back can't be
on show with it), made scaling cost little. Run again the same way on the same day, at a
load average near 9:

| Scenario | Key | Keys | Median | 99% | 99.9% | Longest | Over 16 ms |
|---|---|---|---|---|---|---|---|
| scaled-off | letter | 3,900 | 0.23 ms | 1.19 ms | 73.83 ms | 78.24 ms | 11 |
| scaled-off | `RET` | 390 | 0.56 ms | 0.99 ms | 73.83 ms | 73.83 ms | 2 |
| scaled-off | `C-n` | 7,800 | 0.13 ms | 0.22 ms | 72.59 ms | 76.18 ms | 19 |
| scaled | letter | 3,620 | 0.31 ms | 1.34 ms | 74.01 ms | 80.42 ms | 13 |
| scaled | `RET` | 362 | 0.71 ms | 1.17 ms | 74.32 ms | 74.32 ms | 1 |
| scaled | `C-n` | 7,240 | 0.20 ms | 0.43 ms | 73.31 ms | 77.57 ms | 18 |

Weights are not kept between keys, which would need the changes of text, syntax, faces
and font lock to invalidate them; it is not needed at these times. Keys over 16 ms, 70 to 80 ms
long, came in both runs about as often (9 to 23 of them), so they are not from scaling;
what they are has not been found. Painting is not included, and nothing was measured on
Linux.
