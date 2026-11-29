#!/bin/sh
# Builds the user documentation into target/book and checks it. Needs mdbook.
set -eu
cd "$(dirname "$0")/.."
mkdir -p target
log=target/book.log
if ! "${MDBOOK:-mdbook}" build >"$log" 2>&1; then
    cat "$log"
    exit 1
fi
cat "$log"
if grep -qE '(^| )(WARN|ERROR) ' "$log"; then
    echo "mdbook warned; see above" >&2
    exit 1
fi
python3 -I scripts/check-book.py docs/site target/book
