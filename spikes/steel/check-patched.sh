#!/bin/sh
# Builds the spike against steel-core 0.8.3 with two garbage collector fixes
# (steel-core-0.8.3-*.patch), runs the shared-engine experiments and records the
# output in results-patched.txt. Also builds without the fixes, and with only the
# first, to show what each one repairs. Takes about 20 minutes.
cd "$(dirname "$0")" || exit 1
here=$PWD
work=$here/../../target/spikes-steel-patched
cargo fetch --locked -q || exit 1
src=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/steel-core-0.8.3 | head -1)
[ -d "$src" ] || exit 1
mkdir -p "$work"
cp Cargo.lock Cargo.lock.release
trap 'mv "$here/Cargo.lock.release" "$here/Cargo.lock"' EXIT

# build NAME PATCH...: leaves the spike in $work/NAME/release.
build() {
    name=$1
    shift
    rm -rf "$work/$name-src"
    cp -R "$src" "$work/$name-src" || exit 1
    for p in "$@"; do
        patch -s -d "$work/$name-src" -p1 <"$here/$p" || exit 1
    done
    cargo build --release -q --target-dir "$work/$name" \
        --config "patch.crates-io.steel-core.path=\"$work/$name-src\"" || exit 1
}

cargo build --release --locked -q --target-dir "$work/unpatched" || exit 1
build count-only steel-core-0.8.3-gc-count.patch
build patched steel-core-0.8.3-gc-count.patch steel-core-0.8.3-redefine-gc.patch
bin=$work/patched/release/steel-spike

x() {
    perl -e 'alarm shift; exec @ARGV' 600 "$bin" "$@" 2>&1
    status=$?
    [ "$status" -eq 0 ] || echo "$* : exit status $status (101 = panic, 142 = killed after 600 s)"
}

# Like `x`, and also reports peak memory (macOS `time -l`).
xm() {
    /usr/bin/time -l perl -e 'alarm shift; exec @ARGV' 600 "$bin" "$@" 2>&1 |
        awk '/maximum resident set size/ { printf "  peak memory: %d MB\n", $1 / 1048576; next }
             /^ *[0-9]+  [a-z]/ || /real.*user.*sys/ { next }
             { print }'
}

{
    echo "# $(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m), $(uname -sr), $(rustc -V)"
    echo "# steel-core 0.8.3 with both patches, feature sync"
    echo "## Definitions shared between Scheme threads"
    x shared-definitions
    echo "## Crash reproduction, 10 runs per heap size"
    for live in 0 1000 10000 100000 1000000; do
        failed=0
        for _ in 1 2 3 4 5 6 7 8 9 10; do
            perl -e 'alarm shift; exec @ARGV' 300 "$bin" shared-alloc $live >/dev/null 2>&1 || failed=$((failed + 1))
        done
        echo "shared-alloc live=$live: $failed of 10 runs crashed or hung"
    done
    echo "## Soak: data reachable only from each thread's stack is verified"
    x shared-soak 120 0 redefine
    x shared-soak 120 1 redefine
    for _ in 1 2 3; do x shared-soak 120 3 redefine; done
    echo "## Scheme values kept by Rust"
    x host-held bare 2>&1 | grep -v '^note:' | head -6
    x host-held rooted 2>&1 | grep -v '^note:' | head -6
    echo "## Runs that crashed before (command = 20 allocations)"
    for live in 0 10000 100000 1000000; do
        x pauses shared $live
        x pauses define $live
    done
    echo "## Interactive command beside an allocating background thread"
    for live in 10000 100000 1000000; do
        for garbage in cyclic acyclic; do xm shared-pauses $live $garbage; done
    done
    echo "## Host rules"
    x idle-main plain
    x idle-main safepoint
    x moved-engine unmoved
    x moved-engine moved
    echo "## Interrupt"
    x interrupt gc
    x interrupt-background
    echo "## Errors about awkward values"
    for k in long nested cyclic; do x error-display $k | grep -v '^note:' | cut -c1-200 | head -6; done
    echo "## Cost of keeping shadowed definitions"
    xm redefine-cost 20000
    bin=$work/unpatched/release/steel-spike
    echo "(without the patches)"
    xm redefine-cost 20000

    echo "## Control: without the patches"
    x shared-soak 60 3 redefine 2>&1 | grep -v '^note:' | head -4
    bin=$work/count-only/release/steel-spike
    echo "## Control: first patch only"
    x shared-soak 60 3 keep
    x shared-soak 60 3 redefine
} 2>&1 | sed -e "s|$work|<work>|g" -e "s|$HOME|~|g" | tee results-patched.txt
