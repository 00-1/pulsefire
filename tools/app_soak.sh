#!/usr/bin/env bash
# One Actions step per suite so a stuck simulation cannot hide later checks.
# `build SUITE...` only builds, all at once: the suites time frames, so they
# run one after the other, but linking need not.
set -euo pipefail
suite=${1:?expected Quest integration test name}
shift
run=(--test "$suite" -- --nocapture)
if [[ $suite == build ]]; then
    run=(--no-run)
    for t in "$@"; do run+=(--test "$t"); done
fi
log=$(mktemp)
trap 'rm -f "$log"' EXIT

# Include cold compilation in the deadline. Kill the whole process group,
# including libtest, before the next step needs Cargo's target lock.
status=0
timeout --verbose -k 15s 8m cargo test --release --features desktop \
    --manifest-path crates/quest/Cargo.toml "${run[@]}" \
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
