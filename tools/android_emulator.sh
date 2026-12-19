#!/bin/bash
# Run the x86_64 APK in a booted Android emulator and check its log.
# Usage: tools/android_emulator.sh APK OUTDIR
set -u
APK=$1 OUT=$2 PKG=uk.home.pulsefire
LOG=$OUT/logcat.txt
mkdir -p "$OUT"
FAIL=0
fail() { echo "FAILED: $*"; FAIL=1; }
# wait_log SECONDS PATTERN
wait_log() {
    for _ in $(seq "$1"); do grep -qaE "$2" "$LOG" && return 0; sleep 1; done
    return 1
}

adb root; sleep 2; adb wait-for-device
# The emulator sets its own log size just after boot, which drops lines:
# wait for that, then follow the log from the host.
sleep 10
adb logcat -G 16M; adb logcat -c
adb logcat -v threadtime > "$LOG" & LOGCAT=$!
trap 'kill $LOGCAT 2>/dev/null' EXIT
adb install -r "$APK" || exit 1
adb shell cmd gpu vkjson > "$OUT/vulkan.json"

# No OpenXR runtime here: the app must load, say so and leave without a crash.
adb shell am start -W -n $PKG/android.app.NativeActivity
wait_log 30 'pulsefire: .*pulsefire .* starting' || fail "the app never started"
wait_log 30 'pulsefire: .*pulsefire exited' || fail "the app did not leave without a runtime"
sleep 2
adb shell dumpsys media.audio_flinger > "$OUT/audio_flinger.txt"
grep -aE ' pulsefire|OpenXR|F DEBUG|AndroidRuntime|AAudio|F libc' "$LOG" | cut -c1-240 | head -150
grep -qaE 'F DEBUG|F libc|FATAL EXCEPTION' "$LOG" && fail "a crash is in the log"
exit $FAIL
