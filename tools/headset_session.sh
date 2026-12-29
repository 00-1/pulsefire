#!/usr/bin/env bash
# bash tools/headset_session.sh path/to.apk
set -euo pipefail
umask 077
[[ $# == 1 && -f $1 ]] || { echo "Supply one APK" >&2; exit 2; }
reader=$(dirname "$0")/headset_log.py
out=$(mktemp -d ./pf-session.XXXXXXXX)
pkg=uk.home.pulsefire
echo "Private files in $out. Share only the report."
adb install -r "$1"
uid_num=$(adb shell cmd package list packages -U "$pkg" | tr -d '\r' |
    awk '$1=="package:uk.home.pulsefire" {sub(/^uid:/,"",$2); print $2}')
[[ $uid_num =~ ^[0-9]+$ ]] || { echo "Cannot identify installed game" >&2; exit 1; }
since=$(adb shell date +%s.%3N | tr -d '\r')
[[ $since =~ ^[0-9]+\.[0-9]+$ ]] || { echo "No device timestamp" >&2; exit 1; }

adb logcat -b main --uid="$uid_num" -v threadtime -T "$since" -s pulsefire:I >"$out/game.log" &
logger=$!
stop() {
    kill "$logger" 2>/dev/null || :
    wait "$logger" 2>/dev/null || :
}
trap stop EXIT
sleep 1
kill -0 "$logger" || { echo "Logcat startup failed" >&2; exit 1; }
finish() {
    trap '' INT
    status=0
    crashes=unknown
    if ! kill -0 "$logger" 2>/dev/null; then
        echo "Logcat stopped early. Capture may be incomplete." >&2
        status=1
    fi
    stop
    trap - EXIT

    # Keep only signal numbers and relative PCs from this package's debuggerd dump.
    if adb logcat -b crash -d -T "$since" -v threadtime -s DEBUG:F |
        awk '$6=="DEBUG" || $6=="DEBUG:" {
            key=$3 "/" $4
            if (/\*\*\* \*\*\*|Cmdline:|>>>/) own[key]=0
            if (/>>> uk\.home\.pulsefire <<</) {own[key]=1; print "native crash"}
            if (!own[key]) next
            for (i=7;i<NF;i++) {
                if ($i=="signal" && $(i+1)~/^[0-9]+$/) print "signal",$(i+1)
                if ($i=="pc" && $(i+1)~/^[[:xdigit:]]+$/)
                    print "pc",$(i+1),($0~/libpulsefire\.so/ ? "libpulsefire.so" : "other")
            }
        }' >"$out/crash.txt"; then
        crashes=$(awk '/^native crash$/{n++} END{print n+0}' "$out/crash.txt")
    else
        echo "Crash buffer unavailable" >&2
        status=1
    fi

    # Keep live saves separate from the report. Skip caches and cleared slots.
    pack='cd files || exit 1
    set --
    for f in player.txt last-panic.txt profile.txt p[234]/profile.txt replays/*.pfr p[234]/replays/*.pfr; do
        if [ -f "$f" ]; then set -- "$@" "$f"; fi
    done
    [ "$#" -gt 0 ] && tar -cf - "$@"'
    if adb shell run-as "$pkg" id >/dev/null 2>&1 &&
        adb exec-out "run-as $pkg sh -c '$pack'" >"$out/private.tar" &&
        tar -tf "$out/private.tar" >/dev/null; then
        echo "Private save archive captured. A saved panic may predate this session."
    else
        echo "Save pull unavailable or incomplete (expected on release)." >&2
    fi
    python3 "$reader" --page "$out/game.log" >"$out/report.txt"
    echo "Native dumps observed $crashes" >>"$out/report.txt"
    if (( status )); then echo "WARNING incomplete capture" >>"$out/report.txt"; fi
    cat "$out/report.txt"
    if grep -q '^NO PULSEFIRE' "$out/report.txt"; then exit 1; fi
    exit "$status"
}
trap finish INT
echo "Launch Pulsefire now. After returning to menu or waiting for crash output, press Enter."
read -r || :
finish
