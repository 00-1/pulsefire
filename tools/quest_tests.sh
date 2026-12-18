#!/bin/sh
# Host tests of crates/quest in three shards at once (about 20 s instead of
# over a minute). Every test runs; a failure in any shard fails the script.
cd "$(dirname "$0")/../crates/quest" || exit 1
[ -f ~/.local/zigcc/env.sh ] && . ~/.local/zigcc/env.sh
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cargo test --lib --no-run 2> "$tmp/build" || { cat "$tmp/build"; exit 1; }
bin=$(sed -n 's/.*(\(.*\))$/\1/p' "$tmp/build" | tail -1)
"$bin" --list 2>/dev/null | sed -n 's/: test$//p' > "$tmp/all"
[ -s "$tmp/all" ] || { echo "no tests found"; exit 1; }
for i in 0 1 2; do
  ( awk "NR%3==$i" "$tmp/all" | xargs "$bin" --exact --test-threads=2 > "$tmp/$i" 2>&1; echo $? > "$tmp/rc$i" ) &
done
wait
rc=0
for i in 0 1 2; do
  [ "$(cat "$tmp/rc$i")" = 0 ] || { rc=1; cat "$tmp/$i"; }
  grep 'test result' "$tmp/$i"
done
echo "$(wc -l < "$tmp/all") tests"
exit $rc
