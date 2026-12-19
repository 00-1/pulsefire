#!/usr/bin/env bash
# Usage: assemble_apk.sh [debug|release]
# Both ABIs fetch Gradle plugins and the OpenXR loader on shared runners.
set -euo pipefail
case "${1:-debug}" in
    debug) task=assembleDebug ;;
    release) task=assembleRelease ;;
    *) echo "usage: $0 [debug|release]" >&2; exit 2 ;;
esac
log=$(mktemp)
trap 'rm -f "$log"' EXIT

for delay in 30 60 0; do
    if gradle -p android --no-daemon "$task" 2>&1 | tee "$log"; then
        exit 0
    else
        status=$?
    fi

    # Only back off on transient network errors from this attempt.
    if (( delay == 0 )) || ! grep -Eiq \
        'status code (408|429|50[0234])\b|too many requests|connection (reset|timed out)|read timed out|temporary failure in name resolution' "$log"; then
        exit "$status"
    fi
    echo "::warning::Gradle network failure, retrying in ${delay}s"
    sleep "$delay"
done
