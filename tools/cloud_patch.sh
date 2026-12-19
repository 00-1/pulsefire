#!/usr/bin/env bash
# Hand commits from a cloud session (which cannot push) to the harvester on the Wyse.
#   tools/cloud_patch.sh pack <lane> "<title>"   rebase on origin/main, check, pack; prints the META line
#   tools/cloud_patch.sh part <i>                prints part i; run once per part, each in its OWN tool call
set -euo pipefail
D=${TMPDIR:-/tmp}/pf-patch
case "${1:-}" in
pack)
  lane=$2; title=${3//[<>]/}
  [ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "commit your changes first"; exit 1; }
  git fetch -q origin main
  git rebase -q origin/main || { echo "rebase conflict: resolve it, git rebase --continue, test, pack again"; exit 1; }
  base=$(git rev-parse origin/main)
  [ -n "$(git rev-list "$base"..HEAD)" ] || { echo "no commits to pack"; exit 1; }
  git diff --check "$base" HEAD || { echo "fix the whitespace errors above"; exit 1; }
  [ -z "$(git diff --name-only "$base" HEAD -- .github)" ] || { echo "leave .github alone: the harvester refuses it"; exit 1; }
  rm -rf "$D"; mkdir -p "$D"
  git format-patch --stdout "$base"..HEAD | tee "$D/patch" | gzip -9n > "$D/gz"
  base64 -w 0 "$D/gz" | split -b 20000 -d -a 3 - "$D/part."
  n=$(ls "$D"/part.* | wc -l); sha=$(sha256sum "$D/gz" | cut -d' ' -f1)
  echo "$n $sha" > "$D/meta"; git diff --shortstat "$base" HEAD
  [ "$(wc -l < "$D/patch")" -le 3500 ] || echo "WARNING: patch is $(wc -l < "$D/patch") lines, the limit is about 3000"
  echo "<<<PULSEFIRE-META set=$sha parts=$n base=$base lane=$lane title=$title>>>"
  echo "Now run 'tools/cloud_patch.sh part <i>' for i = 1 to $n, one per tool call." ;;
part)
  read -r n sha < "$D/meta"
  echo "<<<PULSEFIRE-PART $2/$n set=$sha>>>"; cat "$D/part.$(printf %03d $(($2 - 1)))"; echo; echo "<<<END-PART>>>" ;;
*) sed -n 2,4p "$0"; exit 1 ;;
esac
