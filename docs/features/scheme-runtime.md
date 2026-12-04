# Scheme runtime

Maintainer notes for `crates/vyne-script`. The choice of Steel and its risks are in
[decision 0001](../decisions/0001-scheme-runtime.md); what is written in Scheme is in
[decision 0009](../decisions/0009-features-in-scheme.md).

**State:** the crate runs commands written in Scheme for the editor's core, with a first
set of Rust helpers, and declares Vyne's own commands and keys. The [server](server.md)
runs it.

## Parts

| Part | Where |
|---|---|
| Patched `steel-core` 0.8.3, feature `sync` | `vendor/steel-core`, selected by `[patch.crates-io]` |
| Patched `steel-parser` 0.8.3 | `vendor/steel-parser`, selected the same way |
| The script thread | `crates/vyne-script/src/host.rs` |
| Running the core's commands | `src/runtime.rs` |
| What a running command is given | `src/context.rs` |
| The Rust helpers and their documentation | `src/helpers.rs` |
| Scheme loaded into every engine | `src/prelude.scm` |
| Vyne's commands, keys and modes | `src/commands.scm` |
| [Help](help.md) | `src/help.scm` |
| [Menus](menus.md) | `src/menus.scm` |
| Commands that ask for arguments (`define-interactive`) | `src/interactive.scm` |
| [Tasks](tasks.md) | `src/tasks.rs`, `src/tasks.scm` |
| [Defining a name again](#defining-again) | `src/redefine.rs` |
| Documentation of the `%` functions | `src/internal.scm` |
| Documentation records and reference pages | `src/documentation.rs` |
| Command tests, and the reference check | `tests/commands.rs`, `tests/built_ins.rs`, `tests/bindings.rs`, `tests/reference.rs` |
| Host rule and patch tests | `crates/vyne-script/tests/host.rs` |
| Heap soak | `crates/vyne-script/tests/soak.rs` |

## The script thread

`ScriptThread` owns one engine and runs jobs in the order they are submitted.

- A job is a closure that gets the engine, and a callback that gets the outcome. The
  callback runs exactly once, normally on the script thread: pass the answer on and do
  nothing else there.
- `interrupt` stops a running job, or cancels one that has not started. It returns at
  once. It sets a flag in the engine that makes every following instruction raise an
  error, and the thread clears the flag when the job has ended. This relies on
  Vyne's [interrupt patch](#interrupts).
- An interrupted job answers `Interrupted` even if it finished first.
- A panic answers `Panicked`, and the engine is replaced by running the setup again.
  The old engine is leaked, since dropping it is not known to be safe.
- If the setup panics, the thread ends and every job answers `Stopped`.
- Dropping the handle interrupts the running job, answers the others `Stopped` and
  does not wait for the thread.

## Running commands

The core asks for a command with an effect and takes the outcome as an event
([how the core waits](state-machine.md#script-commands)). `Runtime` is the other end:

| Call | For | Reports |
|---|---|---|
| `run` | `Effect::RunScript` | `Event::Define` and `Event::Bind` for what was newly declared, then `Event::ScriptDone` |
| `interrupt` | `Effect::InterruptScript` | Nothing more than the call's `ScriptDone` |
| `evaluate` | Loading code | `Event::Define`, `Event::Bind`, then calls its own callback |

`spawn` returns once the engine is ready, having reported Vyne's own commands and keys.
A server must give those to its `Editor` before it takes any client.

What a server must keep to:

- The report callback runs on the script thread, and on [task](tasks.md) threads for a
  task's end. It must only queue the event for whoever owns the `Editor`, and never
  block: use an unbounded queue.
- Every source of events (clients, file workers, these reports) must feed one ordered
  queue. `Define` is reported before `ScriptDone`, and a waiting key relies on that
  order, which separate channels could reverse.
- `run`, `interrupt` and `evaluate` take `&mut self`: carry out the core's effects in
  order from one place.

- **Commands** written in Scheme are kept there, in the hash table `%commands`.
  `define-command` declares to the core first, so a refused definition changes nothing.
  `define-helper-command` and `bind-key` only declare; a command's documentation
  travels with its definition to the core's registry. Definitions
  are reported before the outcome of the call that made them, so that a key waiting for
  that call can run them. A definition made by a command that then fails stays.
- **A command as a value** is the structure `%command`, which holds only the name.
  `bind-key` and `bind-key-in` turn it into the name, so the core's bindings stay
  strings and a key follows a command that is defined again. `define-command` and
  `define-helper-command` return one. `name_commands` in `runtime.rs` defines one under
  the name of each of Vyne's own commands, after its Scheme has loaded, skipping names
  Scheme already has: only `newline`. A procedure is never looked up to find its
  command, since Steel treats some distinct procedures as the same and the core's own
  commands have none. A value cannot be called, and `run-command!` takes only a name.
- **The context** (`cx`) is an opaque value holding the call. Helpers read the
  snapshot and gather edits, a selection, messages and actions. It is closed when the
  command returns, so one kept in a variable is useless afterwards.
- **Positions** are byte offsets in the text the command was given, for reading and for
  edits. A command cannot read the result of its own edits. Only the selection it sets
  is in the resulting text. Helpers check positions as they are given; overlap of edits
  and the fit of the selection are checked when the command returns.
- **Errors** of any kind, including interrupts and panics, become a message starting
  with the command's name, and none of the command's edits happen.
- **After a panic** the setup builds a new engine and loads Vyne's own Scheme. Commands
  defined since the start are gone: the core still lists them, and running one says so.
  The next command's report declares the built-in commands and keys again, which
  restores any that had been replaced or rebound.
- Rust keeps no Scheme values, only strings and the core's types.

### Defining again

A second `define` in Steel makes a new variable, and compiled callers keep the old one
([decision 0001](../decisions/0001-scheme-runtime.md#redefinition)). `redefine.rs` reads
code before it is evaluated and edits the text:

- A top-level `define` of a name in `Declared::defined` becomes `set!`, with a `lambda`
  for a function. The set holds what Vyne's Scheme defines and what user code has defined.
- Steel refuses to assign some names of its own, such as `round`, even once a user has
  defined them. For a name that had a value before the user gave it one, `run_code` asks
  Steel by trying `(set! name name)`; where that fails, the code keeps its `define`.
- A first definition is followed by `(set! name name)`. Steel then does not write the
  function's body into callers compiled with it. Vyne's own Scheme is loaded so too, so
  that users can replace its parts.
- Such an edit at the end of the code makes its value one not to show.

It applies to `Runtime::evaluate` and to evaluating from a command. Code that cannot be
read is passed to the engine as it is, to report. The edits move later characters, so a
column in an error after one, on the same line, is off.

### Adding a helper

Write a method on `Context`, then add its entry to the `helpers!` list in
`helpers.rs`: name, category, arguments, description and example. The entry both
registers and documents it. Then write the reference:

```sh
VYNE_BLESS=1 cargo test -p vyne-script --test all reference::
```

`every_documented_example_runs` runs each example inside a command, with `cx` bound,
against a small buffer. A helper must return quickly, since it cannot be interrupted.
A function written in Scheme documents itself with `%document!`, as `define-command`
does in the prelude. Those whose names begin with `%` are documented together in
`internal.scm`, under the category `internal`, whether written in Scheme or registered
in Rust. `every_function_vyne_defines_is_documented` finds them by reading the Scheme
sources and the `register_fn` calls in `runtime.rs`, `style.rs` and `tasks.rs`; a function registered
from another file must be added to its list.

## Rules from decision 0001

| Rule | Where it is kept |
|---|---|
| Create the engine on its thread; never move or clone it | `work` calls the setup; the engine never leaves it |
| Wait for work at a safepoint | `work`'s receive loop |
| Interrupt, and clear the interrupt when the job ends | `interrupt` and `work` |
| Catch panics | `work` |
| Start background threads from Scheme, and replace those that die | `tasks.scm`; a dead worker is found when a task is next started or cancelled |
| Helpers must be short or cancellable | Up to whoever registers them |
| Root every Scheme value Rust keeps | Nothing keeps one: task procedures stay in Scheme |

## Interrupts

In Steel 0.8.3 an interrupt and the collector's pause use the same two flags, and
`interrupt()` writes them one after the other without waking the thread. Two things
followed:

- An interrupt that crossed another write, such as a collection ending, left the thread
  paused with nothing to wake it. The script thread hung for good, and repeating the
  interrupt did not help.
- An interrupt could let a thread run on while another thread was collecting.

`steel-core-0.8.3-interrupt.patch` gives interrupts their own flag. A pause neither
ends an interrupt nor is ended by one. `interrupt()` is undone by the new
`clear_interrupt()`, not by `resume()`; `thread-resume` does both, so a Scheme thread
that is interrupted and then resumed behaves as before.

## Licences

Adding Steel brought the workspace to 167 packages. All are under licences that can be
combined with [Vyne's](../decisions/0006-license.md). Four (`im`, `im-rc`, `bitmaps`,
`sized-chunks`) are MPL-2.0 or later, which allows that because they carry no notice
ruling it out. The versions are those the M0 spike tested.

## The vendored copies

`vendor/steel-core` and `vendor/steel-parser` are the published crates, without their
lock files, with the five patches in `spikes/steel/` and the licence texts from
`vendor/steel-licenses/` (the packages omit them; they were taken from upstream commit
`11a57adc`). Steel is MIT or Apache-2.0.

```sh
scripts/vendor-steel.sh --check   # compare with the published crates and patches
scripts/vendor-steel.sh           # recreate the copies
```

Do not edit the vendored copies by hand. Change a patch, run the script, and run the
soak. CI runs the check. To move to a new Steel version, change the version and
checksums in the script, refit the patches, and rerun `spikes/steel/check-patched.sh`
as well as the tests. That spike covers the two collector patches; the host tests cover
the interrupt and parser patches. The tests of the safepoint patch failed in about 1 run
in 80 without it, so after a change to it,
[run them many times](../decisions/0011-tasks.md#a-panic-on-a-task-thread).

## Testing

`scripts/check.sh` runs the host tests and a ten second soak. For a longer one:

```sh
VYNE_SOAK_SECONDS=600 cargo test -p vyne-script --test soak -- --nocapture
```

On 2026-11-28, on an Apple M2:

- Soaks of 10 s, 420 s and 600 s found no damaged value (the longest: 33,815 rounds
  and 204 collections).
- With only the redefinition patch removed, two runs found damaged values within about
  3 seconds. With the count patch removed, with or without the other, four runs
  panicked within a second. So a short soak does notice a missing collector patch.
- Without the interrupt patch, the host tests hung in 3 of 150 runs on a loaded
  machine. The two tests of that patch failed in 5 of 5 runs without it.
- With all four patches, 1,500 runs of the host tests had no hang or failure, 600 of
  them beside a soak and compiler builds.
- The parser test failed in 5 of 5 runs without its patch and passed in 5 of 5 with it.
- With the interrupt patch but not yet the parser patch, 2 of 400 runs were stopped
  after 40 seconds without their state being captured, and another hit the parser
  panic. A panic of that kind can leave a test waiting past that limit, which would
  explain the two, but this was not shown.
- A loop computing `(fib 30)` took about 172 ms before the interrupt patch and 173 ms
  with it, which is within the variation between runs.
- Of 12 bugs planted in `host.rs`, the host tests caught 11. The other makes the
  thread remember cancellations of jobs that have already ended, which wastes a little
  memory and changes nothing else.

`tests/commands.rs` wires an `Editor` to a `Runtime` as a server would. It covers what
commands read and do, mistakes, a context kept too long, redefinition, a command that
never ends, a panic, and every documented example. Of 19 bugs planted across the
runtime, context, prelude and documentation, it caught 17 as first written and all 19
after two tests were extended.

`tests/built_ins.rs` checks the declared commands: documentation, which of them are
Rust, the keys page, each example, recovery from a panic, and that the commands written
in Scheme do exactly what the core's helpers of the same names do over random keys and
selections. Of 16 bugs planted in `commands.scm` and the declaring code, 14 were caught
as first written. One survivor was code with no effect, since removed, and the other is
now tested.

## Known gaps

- Steel's own code produces five compiler warnings in the build.
- Starting an engine may create a `steel` directory under the user's data directory,
  and Scheme's `require` searches it (or `STEEL_HOME`). Vyne does not yet set its own
  location, so modules installed for other programs are visible.
- Starting an engine panics if the process's working directory has been deleted, so
  every job then answers `Stopped`. The server must not start the thread in a directory
  that can disappear.
- Scheme code has the access Steel gives it, including to files and processes.
- A Rust helper cannot be interrupted. `C-g` does not reach [tasks](tasks.md), which are
  cancelled by number.
- One thread runs all commands. A command that does not end delays every session's
  script commands until its own user presses `C-g`. Nothing times it out.
- A user's code is loaded by the [init file and evaluation](configuration.md). It is not
  run again for the engine built after a panic, and a built-in command that Scheme had
  replaced is restored only when the next command reports, so one key can be lost to the
  missing replacement.
- The documentation rule holds for helpers in the list and for commands. A function
  made with a plain `define`, or registered on the engine some other way, has none.
- The soaks are minutes long, on one machine. The risks listed in decision 0001 remain.
- **One unexplained hang.** On 2026-11-28, in the eighth of fifteen repeated test runs, a
  soak round did not finish within 120 s. 60 further runs of the soak alone all passed. The
  test builds its own engine, and the script thread and Steel copies had not changed.
  Nothing shows what hung. If it recurs, sample the process before ending it.
- Latency through this host has been
  [measured](../decisions/0009-features-in-scheme.md#latency) on one machine only.
