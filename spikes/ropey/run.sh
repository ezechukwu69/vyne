#!/bin/sh
# Runs the text storage spike and records the output in results.txt. Needs Rust 1.100
# or newer for Zed's rope.
cd "$(dirname "$0")" || exit 1
cargo build --release --locked -q || exit 1
{
    echo "# $(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m), $(uname -sr), $(rustc -V)"
    # Timings vary, so record three runs.
    for run in 1 2 3; do
        echo "## Run $run"
        ../../target/spikes/release/ropey-spike
    done
    echo "## Batched edits"
    ../../target/spikes/release/ropey-spike batch
} 2>&1 | sed "s|$HOME|~|g" | tee results.txt
