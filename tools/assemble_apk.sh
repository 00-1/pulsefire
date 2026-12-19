#!/usr/bin/env bash
# Both ABIs fetch Gradle plugins and the OpenXR loader on shared runners.
set -euo pipefail
log=$(mktemp)
trap 'rm -f "$log"' EXIT

for delay in 30 60 0; do
    if gradle -p android --no-daemon assembleDebug 2>&1 | tee "$log"; then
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
