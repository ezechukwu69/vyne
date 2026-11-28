#!/bin/sh
# Runs the protocol spike and records the output in results.txt.
cd "$(dirname "$0")" || exit 1
cargo build --release --locked -q || exit 1
{
    echo "# $(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m), $(uname -sr), $(rustc -V)"
    ../../target/spikes/release/protocol-spike
} 2>&1 | sed "s|$HOME|~|g" | tee results.txt
