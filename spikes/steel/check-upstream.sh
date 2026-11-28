#!/bin/sh
# Re-runs the failing Steel cases against an upstream commit instead of the
# 0.8.3 release, and records the output in results-master.txt.
cd "$(dirname "$0")" || exit 1
rev=${1:-b4c8eb61d75926527ef56a15d61ef09cc7a1bbc2}
url=https://github.com/mattwparas/steel
target=../../target/spikes-steel-master
cp Cargo.lock Cargo.lock.release
trap 'mv Cargo.lock.release Cargo.lock' EXIT
cargo build --release -q --target-dir "$target" \
    --config "patch.crates-io.steel-core.git=\"$url\"" \
    --config "patch.crates-io.steel-core.rev=\"$rev\"" || exit 1
bin=$target/release/steel-spike
{
    echo "# $url at $rev"
    for case in clone-heap clone-native "shared-alloc 10000" "shared-alloc 100000" "idle-main plain" "moved-engine moved"; do
        echo "## $case"
        # shellcheck disable=SC2086 # the case is a command and its argument
        perl -e 'alarm shift; exec @ARGV' 60 "$bin" $case 2>&1 | grep -v '^note:'
    done
} 2>&1 | sed "s|$HOME|~|g" | tee results-master.txt
