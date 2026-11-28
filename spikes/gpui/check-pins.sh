#!/bin/sh
# Can the published gpui-component and gpui-wry releases be used together? Asks
# Cargo to resolve each pair and records the answer in results-pins.txt.
cd "$(dirname "$0")" || exit 1
work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
resolve() {
    mkdir -p "$work/$1/src"
    : >"$work/$1/src/lib.rs"
    printf '[package]\nname = "pins"\nversion = "0.0.0"\nedition = "2024"\n\n[dependencies]\ngpui-component = "=%s"\ngpui-wry = "=%s"\n\n[workspace]\n' \
        "$1" "$2" >"$work/$1/Cargo.toml"
    if out=$(cargo generate-lockfile --manifest-path "$work/$1/Cargo.toml" 2>&1); then
        echo "gpui-component $1 with gpui-wry $2: resolves"
    else
        echo "gpui-component $1 with gpui-wry $2: does not resolve"
        echo "$out" | grep -E 'failed to select|versions that meet|gpui-pre' | head -8
    fi
}
{
    echo "# $(cargo -V), $(date -u +%Y-%m-%d)"
    resolve 0.11.0 0.7.3
    resolve 0.7.3 0.7.3
} 2>&1 | sed "s|$work|<tmp>|g" | tee results-pins.txt
