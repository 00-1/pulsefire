#!/usr/bin/env bash
# From the project root, pass the original tree or its Git revision.
set -euo pipefail
base=${1:-HEAD}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export LISTEN="$PWD/listen"
mkdir -p "$LISTEN"
for version in old new; do
    dir="$work/$version"
    mkdir "$dir"
    src=.
    if [[ $version == old ]]; then src=$base; fi
    if [[ -d $src ]]; then
        tar -C "$src" --exclude=target -cf - crates assets Cargo.toml Cargo.lock | tar -C "$dir" -xf -
    else
        git archive "$src" crates assets Cargo.toml Cargo.lock | tar -C "$dir" -xf -
    fi
    cp tools/listen.rs "$dir/crates/quest/src/harness/listen.rs"
    if [[ $version == old ]]; then
        sed -i '/\/\/ new only/d' "$dir/crates/quest/src/harness/listen.rs"
    fi
    printf '\n#[cfg(test)] mod listen;\n' >> "$dir/crates/quest/src/harness.rs"
    VERSION="$version" CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_TEST_OPT_LEVEL=1 \
        cargo test --manifest-path "$dir/crates/quest/Cargo.toml" --lib harness::listen::render -- --exact --nocapture
done
