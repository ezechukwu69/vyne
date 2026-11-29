# 0001: Scheme runtime

Date: 2026-11-28. Status: accepted, with risks the project owner should review.

**Requirement from the owner:** Scheme definitions are shared. This replaces an earlier
draft of this record that chose separate engines per thread, which was rejected for
that reason.

## Decision

Use Steel (`steel-core` 0.8.3) with the `sync` feature, **one engine shared by all
Scheme threads**, and **five patches to its threading**:

| Patch (in `spikes/steel/`) | Without it |
|---|---|
| `steel-core-0.8.3-gc-count.patch` | With two or more Scheme threads and a large heap, the allocator panics |
| `steel-core-0.8.3-redefine-gc.patch` | With two or more Scheme threads, redefining a global frees live data held by other threads |
| `steel-core-0.8.3-interrupt.patch` (added in M1) | Interrupting a script can hang its thread for good, or let it run during another thread's collection ([details](../features/scheme-runtime.md#interrupts)) |
| `steel-parser-0.8.3-interner.patch` (added in M1) | Two threads parsing the same new number literal at once can panic |
| `steel-core-0.8.3-safepoint-panic.patch` (added in M2) | A panic in a function Rust gave Scheme, on one thread, can crash or hang the process once there are others ([details](0011-tasks.md#a-panic-on-a-task-thread)) |

Vyne carries patched copies of `steel-core` and `steel-parser` until upstream has
equivalent fixes: since M1, in `vendor/`, selected with `[patch.crates-io]`
([notes](../features/scheme-runtime.md)). None of the bugs has been reported upstream
yet.

## Rules for the host

Each rule answers a failure seen in the spike.

1. Create the engine on the thread that will use it. A moved engine with a spawned
   thread stalled.
2. While the interactive thread waits for work, wait inside `enter_safepoint`.
   Otherwise a background thread's collection stalls.
3. **Never call `Engine::clone`.** A clone shares the heap without sharing thread
   coordination: its collections overwrote 1,764 of 2,000 values of the original.
4. Start background threads from Scheme (`spawn-native-thread`) and send them closures
   through Scheme channels. This is the safe route to another thread.
5. To stop a runaway interactive command, call `interrupt()`, and
   `clear_interrupt()` once it has returned. This needs the third patch: without it,
   M0 had to repeat the interrupt, and M1 found that even then the thread could hang.
   Use `thread-interrupt` for a background thread.
6. Catch panics around engine calls and replace background threads that die. A type
   error about a self-referencing value panicked inside Steel's printer.
7. Host functions must be short or cancellable: native code cannot be interrupted.
8. **Root every Scheme value that Rust keeps** (keymaps, hooks, callbacks) with
   `SteelVal::as_rooted`, and keep the result as long as the value. Unrooted closures
   crashed the process; rooted ones came through undamaged.

## Evidence

`results-patched.txt` (written by `check-patched.sh`, patched build unless it says
control):

- **Shared definitions:** a value defined, assigned or mutated on one thread is seen on
  the other.
- **Allocation crash:** 0 of 10 runs failed at each heap size up to 1,000,000 live
  values. Unpatched, 10 of 10 failed at 10,000 and at 100,000 (`results-sync.txt`).
- **Integrity:** soaks keeping data reachable only from thread stacks, with constant
  redefinition, ran 120 s each with 0, 1 and 3 background threads (three times with
  3), up to 146 collections, with no damaged value.
- **Controls:** the unpatched build panicked. With only the first patch, the soak was
  clean for 60 s without redefinition and damaged a value at the 14th collection with
  it.
- **Interrupt** (before the third patch)**:** a looping background thread stopped within
  1 ms with `thread-interrupt`. A looping interactive script stopped beside an
  allocating thread, though not reliably: see M1's
  [notes](../features/scheme-runtime.md#interrupts).
- **Values kept by Rust:** with 200 closures held only in a Rust list, the process
  crashed with a stack overflow; the same closures rooted came through 40 collections
  undamaged.
- **Keeping redefined globals:** the second patch turns off the reclaiming of
  redefined global slots in the whole `sync` build. 20,000 redefinitions of one tiny
  function peaked at 50 MB against 44 MB unpatched, but old definitions are now kept,
  so growth depends on what is redefined. Evaluating large buffers repeatedly will use
  more memory; measure it in M2.
- All of this ran on one machine for minutes, not days. Nothing has been reported
  upstream.

### Pauses

A collection stops every Scheme thread. Latency of a command doing 20 allocations while
a background thread of the same engine allocates:

| Background garbage | Live values | p99 | Longest | Calls over 16 ms | Peak memory |
|---|---|---|---|---|---|
| Reference cycles | 10,000 | 32 µs | 159 ms | 4 of 301,718 | 395 MB |
| Reference cycles | 100,000 | 15 µs | 235 ms | 8 of 838,489 | 1,150 MB |
| Reference cycles | 1,000,000 | 22 µs | 1.3 s | 9 of 2,000,000 | 1,945 MB |
| No cycles | 10,000 | 14 µs | 6 ms | 0 | 53 MB |
| No cycles | 100,000 | 11 µs | 10 ms | 0 | 61 MB |
| No cycles | 1,000,000 | 11 µs | 10 ms | 0 | 166 MB |

Defining a global while a background thread runs took at most 2.5 ms at the 99th
percentile and 119 ms at worst.

## Redefinition

**Done in M2** (`vyne-script/src/redefine.rs`): a user's `define` of a name that Vyne's
Scheme or the user has defined is evaluated as `set!`, and every first definition is
followed by `(set! name name)`, without which Steel writes small functions into their
callers. Steel refuses to assign some names of its own, such as `round`, even after a
user has defined them, so those stay plain definitions. Both problems below are gone for top-level `define`; `struct` and macros are not
covered. What was found:

Running `define` again for an existing function does **not** change callers compiled
earlier, on any thread; they keep calling the old one. `set!` does change them. An
editor user expects redefinition to take effect, so M2 must provide it, for example
by treating redefinition as assignment or by resolving commands by name.

A redefinition that fails is worse. Seen in M1, in unpatched `steel-core` 0.8.3 as
well as ours: after `(define s (car 1))` on an existing `s`, using `s` reports a free
identifier until it is defined again. After a similar failure of a definition made by a
macro, the next use panicked (`env.rs`, index out of bounds). Rule 6 recovers from the
panic, losing definitions made since the start. Loading user code (M2) must not leave
names in this state.

## Alternatives

- **Unpatched shared engine:** crashes.
- **Separate engines without `sync`:** no failures found, but definitions are not
  shared (`results-nosync.txt`). Rejected by the owner.
- **One shared engine used by a single Scheme thread:** shares definitions and avoids
  every multi-thread hazard, but Scheme cannot run concurrently. This is the fallback
  if more heap corruption appears.
- **Another Scheme:** not evaluated. Do so if the fallback is not acceptable either.
- Upstream commit `b4c8eb6` still shows the crash (`results-master.txt`).

## Open risks

1. **There may be more bugs.** Five threading bugs have been found in Steel in a short
   time. Passing soaks lower the risk but do not remove it. Keep the soak in
   `vyne-script`'s tests and run it after every Steel change.
2. **Pauses can break the latency budget.** The 99th percentile is far below 16 ms, but
   single pauses reached 1.3 s under synthetic cyclic garbage. Measure real command
   workloads early in M2.
3. **Carrying patches** costs work at each Steel upgrade.

## Not tested

Rust values held by Scheme during collection (upstream issue 681 reports a deadlock
around such values across blocking calls), continuations across threads, memory use
over long sessions, and anything on Linux beyond the tests CI runs there.
