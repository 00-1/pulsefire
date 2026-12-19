#!/usr/bin/env bash
# Runs a command on a GitHub runner, on your code as it stands, and shows how
# it went. For anything heavier than tools/check.sh while the house PC is busy:
#
#   tools/try.sh 'cargo test --manifest-path crates/quest/Cargo.toml --lib steady_alloc'
#
# Changes to tracked files go along uncommitted; your branch and index are not
# touched. A new file goes along once `git add -N FILE` has named it. The code
# travels on a branch try/<folder>-<time>-<pid>, which is deleted afterwards.
# Interrupt it and the run is cancelled. If GitHub's runners are all taken, the
# run waits its turn.
# Files the command leaves in out/ come back as the artifact "out".
set -euo pipefail
# Bash reads a script as it runs it. Inside braces it is read whole first, so
# that a new version may arrive meanwhile.
{
cmd=${1:?usage: tools/try.sh COMMAND}
cd "$(git rev-parse --show-toplevel)"

new=$(git ls-files --others --exclude-standard)
[ -z "$new" ] || printf 'not sent (git add -N to send):\n%s\n' "$new" >&2

tmp=$(mktemp -d)
branch="try/$(basename "$PWD")-$(date -u +%H%M%S)-$$"
pushed=
id=
over=
cleanup() {
    rm -rf "$tmp"
    # Interrupted: nobody waits for this run any more.
    [ -z "$id" ] || [ -n "$over" ] || gh run cancel "$id" > /dev/null 2>&1 || true
    [ -z "$pushed" ] || git push -q origin --delete "$branch" || echo "left behind: $branch" >&2
}
trap cleanup EXIT
trap 'exit 130' INT TERM

cp "$(git rev-parse --git-path index)" "$tmp/index"
GIT_INDEX_FILE="$tmp/index" git add -u
tree=$(GIT_INDEX_FILE="$tmp/index" git write-tree)
commit=$(git commit-tree "$tree" -p HEAD -m "try: $cmd")
git push -q origin "$commit:refs/heads/$branch" 2> "$tmp/push" || { cat "$tmp/push" >&2; exit 1; }
pushed=1

gh workflow run try.yml --ref "$branch" -f cmd="$cmd" > /dev/null
for _ in $(seq 20); do
    id=$(gh run list -w try.yml -b "$branch" -L 1 --json databaseId -q '.[0].databaseId')
    [ -z "$id" ] || break
    sleep 3
done
[ -n "$id" ] || { echo "the run never appeared" >&2; exit 1; }
echo "$(gh repo view --json url -q .url)/actions/runs/$id" >&2

status=0
gh run watch "$id" -i 15 --exit-status > /dev/null 2>&1 || status=$?
over=1
# The command's own lines, without job, step and time.
gh run view "$id" --log | awk -F'\t' '$2 == "Run"' | cut -f3- | sed -E 's/^\S+Z //' | tail -n "${LINES_SHOWN:-80}"
exit $status
}
