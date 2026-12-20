#!/usr/bin/env bash
# Fails if a merge left its conflict markers in a tracked file. `=======`
# alone is a heading in some documents, so it does not count.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if git grep -nIE '^(<<<<<<<|>>>>>>>)( |$)'; then
    echo 'conflict markers left in the files above' >&2
    exit 1
fi
