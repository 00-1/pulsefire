#!/bin/bash
# Run the x86_64 APK in a booted Android emulator and check its log.
# Usage: tools/android_emulator.sh APK OUTDIR
set -u
APK=$1 OUT=$2 PKG=uk.home.pulsefire
mkdir -p "$OUT"
adb root; adb wait-for-device
adb logcat -G 16M; adb logcat -c
adb install -r "$APK" || exit 1
adb shell getprop ro.build.version.release
adb shell cmd gpu vkjson > "$OUT/vulkan.json"; head -c 600 "$OUT/vulkan.json"
adb shell ls -laR /vendor/etc/openxr /system/etc/openxr /product/etc/openxr 2>/dev/null
adb shell am start -W -n $PKG/android.app.NativeActivity
sleep 20
adb logcat -d > "$OUT/logcat.txt"
adb shell dumpsys media.audio_flinger > "$OUT/audio_flinger.txt"
grep -E 'pulsefire|OpenXR|DEBUG|AndroidRuntime|AAudio' "$OUT/logcat.txt" | head -150
grep -q 'pulsefire .* starting' "$OUT/logcat.txt"
