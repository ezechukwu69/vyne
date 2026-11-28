# Scheme runtime

Maintainer notes for `crates/vyne-script`. The choice of Steel and its risks are in
[decision 0001](../decisions/0001-scheme-runtime.md); what is written in Scheme is in
[decision 0009](../decisions/0009-features-in-scheme.md).

**State:** the crate can run Scheme on its own thread and stop it. **The editor does not
use it yet:** its commands are still Rust, and no helper is exposed to Scheme.

## Parts

| Part | Where |
|---|---|
| Patched `steel-core` 0.8.3, feature `sync` | `vendor/steel-core`, selected by `[patch.crates-io]` |
| Patched `steel-parser` 0.8.3 | `vendor/steel-parser`, selected the same way |
| The script thread | `crates/vyne-script/src/host.rs` |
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

## Rules from decision 0001

| Rule | Where it is kept |
|---|---|
| Create the engine on its thread; never move or clone it | `work` calls the setup; the engine never leaves it |
| Wait for work at a safepoint | `work`'s receive loop |
| Interrupt, and clear the interrupt when the job ends | `interrupt` and `work` |
| Catch panics | `work` |
| Start background threads from Scheme | Up to callers; the tests do |
| Helpers must be short or cancellable | Up to whoever registers them |
| Root every Scheme value Rust keeps | Nothing keeps one |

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
lock files, with the four patches in `spikes/steel/` and the licence texts from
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
the other two.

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

## Known gaps

- Steel's own code produces five compiler warnings in the build.
- Starting an engine may create a `steel` directory under the user's data directory,
  and Scheme's `require` searches it (or `STEEL_HOME`). Vyne does not yet set its own
  location, so modules installed for other programs are visible.
- Starting an engine panics if the process's working directory has been deleted, so
  every job then answers `Stopped`. The server must not start the thread in a directory
  that can disappear.
- Scheme code has the access Steel gives it, including to files and processes.
- A Rust helper cannot be interrupted, and an interrupt does not reach background
  Scheme threads.
- The soaks are minutes long, on one machine. The risks listed in decision 0001 remain.
- No latency has been measured through this host.
