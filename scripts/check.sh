#!/bin/sh
# The checks CI runs, in one go (CI splits them across jobs). Run this before pushing.
set -eu
cd "$(dirname "$0")/.."

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
