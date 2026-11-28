#!/bin/sh
# Recreates vendor/steel-core and vendor/steel-parser: the published 0.8.3 crates
# with Vyne's patches, listed in docs/decisions/0001-scheme-runtime.md, plus the
# licence texts that the packages leave out. With --check, compares the vendored
# copies with that instead of replacing them.
set -eu
cd "$(dirname "$0")/.."

mode=${1-}
case $mode in
'' | --check) ;;
*)
    echo "usage: $0 [--check]" >&2
    exit 2
    ;;
esac

version=0.8.3
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# vendor NAME SHA256
vendor() {
    name=$1
    curl -fsSL --retry 3 -A vyne-build -o "$work/$name.crate" \
        "https://static.crates.io/crates/$name/$name-$version.crate"
    echo "$2  $work/$name.crate" | shasum -a 256 -c - >/dev/null
    tar -xzf "$work/$name.crate" -C "$work"
    tree=$work/$name-$version

    # A path dependency has no use for its own lock file.
    rm "$tree/Cargo.lock"
    # A patch must fit exactly: GNU patch otherwise leaves backup files behind.
    for p in spikes/steel/"$name-$version"-*.patch; do
        patch -s -F0 --no-backup-if-mismatch -d "$tree" -p1 <"$p"
    done
    cp vendor/steel-licenses/LICENSE-MIT vendor/steel-licenses/LICENSE-APACHE "$tree/"

    if [ "$mode" = --check ]; then
        diff -r "$tree" "vendor/$name"
        echo "vendor/$name matches $name $version with Vyne's patches"
    else
        rm -rf "vendor/$name"
        cp -R "$tree" "vendor/$name"
    fi
}

vendor steel-core 1341b81ac9c27acc592a7f76eebeb4a4420d1099d7419f1b1ee9eb7fcca13a15
vendor steel-parser 84f6650f442ea330ed5ed0955ed8b360d5bbc79e01bdf53c9791cae826a0ac28
