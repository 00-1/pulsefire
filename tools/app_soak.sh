#!/usr/bin/env bash
# One Actions step per suite so a stuck simulation cannot hide later checks.
set -euo pipefail
suite=${1:?expected Quest integration test name}
log=$(mktemp)
trap 'rm -f "$log"' EXIT

# Include cold compilation in the deadline. Kill the whole process group,
# including libtest, before the next step needs Cargo's target lock.
status=0
timeout --verbose -k 15s 8m cargo test --release --features desktop \
    --manifest-path crates/quest/Cargo.toml --test "$suite" -- --nocapture \
    2>&1 | tee "$log" || status=$?

if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then
    if (( status != 0 )); then
        {
            echo "### $suite failed (exit $status)"
            echo
            tail -c 8192 "$log" | tail -n 32 | sed 's/^/    /'
        } >> "$GITHUB_STEP_SUMMARY"
    elif [[ ${PULSEFIRE_ALLOC_SITES:-} == 1 ]]; then
        # The profiler can pass even when the preceding allocation gate failed.
        # Show steady call sites separately from expected scene changes.
        sed -n '/^alloc sites, steady play:/,/^alloc sites, transition/{ /^alloc sites, transition/!p; }' "$log" |
            sed 's/^/    /' >> "$GITHUB_STEP_SUMMARY"
    fi
fi
exit "$status"
