#!/bin/sh
# Runs every Steel experiment, one process each, and records the output in
# results-sync.txt and results-nosync.txt.
cd "$(dirname "$0")" || exit 1
bin=../../target/spikes/release/steel-spike

# A second deadline around each process, in case an in-process one cannot fire.
x() {
    perl -e 'alarm shift; exec @ARGV' 300 "$bin" "$@"
    status=$?
    [ "$status" -eq 0 ] || echo "$* : exit status $status (101 = panic, 142 = killed after 300 s)"
}

header() {
    echo "# $(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m), $(uname -sr), $(rustc -V)"
}

# Like `x`, and also reports peak memory (macOS `time -l`).
xm() {
    /usr/bin/time -l perl -e 'alarm shift; exec @ARGV' 300 "$bin" "$@" 2>&1 |
        awk '/maximum resident set size/ { printf "  peak memory: %d MB\n", $1 / 1048576; next }
             /^ *[0-9]+  [a-z]/ || /real.*user.*sys/ { next }
             { print }'
}

pause_and_interrupt_experiments() {
    echo "## GC pause size, one engine (command = 200 allocations)"
    for live in 0 10000 100000 1000000; do
        for garbage in cyclic acyclic; do xm gc-pause $live $garbage; done
    done
    echo "## Isolated engines under load"
    x isolated-stress 30
    echo "## 5. Interrupt"
    for c in loop alloc handler native; do x interrupt $c; done
    for _ in 1 2 3; do x interrupt-race once; done
    for _ in 1 2 3; do x interrupt-race resend; done
    x interrupt-flag
}

with_sync() {
    header
    echo "## 1. Send";             x send
    echo "## 2. Clone";            x clone-bindings; x clone-heap; x clone-native
    echo "## Engine cost";         x engine-cost
    echo "## 3. Blocking natives, shared engine"
    for k in none registered builtin-sleep channel-recv scheme-loop; do x native-stall $k; done
    x idle-main plain;             x idle-main safepoint
    x moved-engine unmoved;        x moved-engine moved
    echo "## Shared engine: crash frequency, 10 runs per heap size"
    for live in 0 1000 10000 100000; do
        failed=0
        for _ in 1 2 3 4 5 6 7 8 9 10; do
            perl -e 'alarm shift; exec @ARGV' 60 "$bin" shared-alloc $live >/dev/null 2>&1 || failed=$((failed + 1))
        done
        echo "shared-alloc live=$live: $failed of 10 runs crashed or hung"
    done
    echo "## 4. Pauses (command = 20 allocations and 20 primitive calls)"
    for live in 0 10000 100000 1000000; do
        for mode in alone shared isolated define; do x pauses $mode $live; done
    done
    x interrupt gc
    pause_and_interrupt_experiments
}

without_sync() {
    header
    echo "## 1. Send (the assertion must fail to compile)"
    cargo check --release --locked --no-default-features --features assert-send 2>&1 |
        grep -m3 -E '^error|cannot be sent|Rc<' || echo "UNEXPECTED: the assertion compiled"
    cargo build --release --locked -q --no-default-features || exit 1
    echo "## Threads from Scheme";  x spawn
    echo "## 5. The interrupt cargo feature"
    cargo build --release --locked -q --no-default-features --features interrupt || exit 1
    x interrupt loop; x interrupt-flag
    cargo build --release --locked -q --no-default-features || exit 1
    echo "## Engine cost";          x engine-cost
    echo "## 4. Pauses (command = 20 allocations and 20 primitive calls)"
    for live in 0 10000 100000 1000000; do
        for mode in alone isolated; do x pauses $mode $live; done
    done
    pause_and_interrupt_experiments
}

cargo build --release --locked -q || exit 1
with_sync 2>&1 | sed "s|$HOME|~|g" | tee results-sync.txt
without_sync 2>&1 | sed "s|$HOME|~|g" | tee results-nosync.txt
rm -f results.txt
