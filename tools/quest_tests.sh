#!/bin/sh
# Host tests of crates/quest, six processes at a time with the long app tests
# first. Every test runs; any failure prints its output and fails the script.
cd "$(dirname "$0")/../crates/quest" || exit 1
[ -f ~/.local/zigcc/env.sh ] && . ~/.local/zigcc/env.sh
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cargo test --lib --no-run 2> "$tmp/build" || { cat "$tmp/build"; exit 1; }
BIN=$(sed -n 's/.*(\(.*\))$/\1/p' "$tmp/build" | tail -1); export BIN
"$BIN" --list 2>/dev/null | sed -n 's/: test$//p' > "$tmp/all"
[ -s "$tmp/all" ] || { echo "no tests found"; exit 1; }
{ grep '::a_mirror_clear\|replay\|practice_tempo' "$tmp/all"; grep -v '::a_mirror_clear\|replay\|practice_tempo' "$tmp/all"; } > "$tmp/order"
xargs -P6 -n1 sh -c 'o=$("$BIN" --exact "$0" 2>&1) && echo "ok $0" || { echo "FAILED $0"; echo "$o"; }' < "$tmp/order" > "$tmp/out"
grep -v '^ok ' "$tmp/out"
ok=$(grep -c '^ok ' "$tmp/out"); all=$(wc -l < "$tmp/all")
echo "$ok of $all tests passed"
[ "$ok" = "$all" ]
