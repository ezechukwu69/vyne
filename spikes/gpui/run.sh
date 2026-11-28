#!/bin/sh
# Runs the GPUI and browser checks and records the output in results.txt. Each
# opens a window for a few seconds. macOS only.
cd "$(dirname "$0")" || exit 1
cargo build --release --locked -q || exit 1
bin=../../target/spikes/release
{
    echo "# $(sysctl -n machdep.cpu.brand_string), macOS $(sw_vers -productVersion), $(rustc -V)"
    grep -m1 -o 'zed?branch=main#[0-9a-f]*' Cargo.lock
    echo "## Text view and IME"
    perl -e 'alarm shift; exec @ARGV' 120 "$bin/gpui-spike" --check || echo "gpui-spike: exit status $?"
    echo "## Browser"
    perl -e 'alarm shift; exec @ARGV' 60 "$bin/browser" --check || echo "browser: exit status $?"
    echo "## Rendered frame"
    cargo run --release --locked -q --features capture --bin gpui-spike -- --check
} 2>&1 | sed "s|$HOME|~|g" | tee results.txt
# Leave the ordinary build in place for the manual checks.
cargo build --release --locked -q
