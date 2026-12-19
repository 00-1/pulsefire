#!/usr/bin/env bash
# Runs a command on a GitHub runner, on your code as it stands, and shows how
# it went. For anything heavier than tools/check.sh while the house PC is busy:
#
#   tools/try.sh 'cargo test --manifest-path crates/quest/Cargo.toml --lib steady_alloc'
#
# Changes to tracked files go along uncommitted; your branch and index are not
# touched. A new file goes along once `git add -N FILE` has named it. The code
# travels on a branch try/<folder>-<time>, which is deleted afterwards.
# Files the command leaves in out/ come back as the artifact "out".
set -euo pipefail
cmd=${1:?usage: tools/try.sh COMMAND}
cd "$(git rev-parse --show-toplevel)"

new=$(git ls-files --others --exclude-standard)
[ -z "$new" ] || printf 'not sent (git add -N to send):\n%s\n' "$new" >&2

tmp=$(mktemp -d)
branch="try/$(basename "$PWD")-$(date -u +%H%M%S)"
pushed=
cleanup() {
    rm -rf "$tmp"
    [ -z "$pushed" ] || git push -q origin --delete "$branch" || echo "left behind: $branch" >&2
}
trap cleanup EXIT

cp "$(git rev-parse --git-path index)" "$tmp/index"
GIT_INDEX_FILE="$tmp/index" git add -u
tree=$(GIT_INDEX_FILE="$tmp/index" git write-tree)
commit=$(git commit-tree "$tree" -p HEAD -m "try: $cmd")
git push -q origin "$commit:refs/heads/$branch"
pushed=1

gh workflow run try.yml --ref "$branch" -f cmd="$cmd" > /dev/null
id=
for _ in $(seq 20); do
    id=$(gh run list -w try.yml -b "$branch" -L 1 --json databaseId -q '.[0].databaseId')
    [ -z "$id" ] || break
    sleep 3
done
[ -n "$id" ] || { echo "the run never appeared" >&2; exit 1; }
echo "$(gh repo view --json url -q .url)/actions/runs/$id" >&2

status=0
gh run watch "$id" -i 15 --exit-status > /dev/null 2>&1 || status=$?
# The command's own lines, without job, step and time.
gh run view "$id" --log | awk -F'\t' '$2 == "Run"' | cut -f3- | sed -E 's/^\S+Z //' | tail -n "${LINES_SHOWN:-80}"
exit $status
