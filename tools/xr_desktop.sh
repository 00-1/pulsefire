#!/bin/sh
# Runs the Quest host on Linux against Monado (OpenXR runtime, null
# compositor, scripted headset and controllers), with the Khronos OpenXR and
# Vulkan validation layers on. Takes under a minute, but for `first`
# and `first-90hz`.
#
#   tools/xr_desktop.sh BINARY [poll4|frame|first|90hz|first-90hz|lost]
#
# `first` is a first launch (calibrate, tutorial, a whole song), about six
# minutes of real time, with the triggers read every 4 ms.
#
# `90hz` is the `frame` session at the Quest's rate. It needs a Monado whose
# null compositor runs at 90 Hz (tools/monado_90hz.sh; MONADO_SERVICE is its path) and leaves out
# the layers, the glow and most pixels, since the GPU here is software.
#
# `first-90hz` is the first launch at that rate, in the same way.
#
# `lost` loses the session in a song with a picture still on the GPU. The
# binary needs the feature fault-injection for it.
#
# Debian trixie packages: monado-service libopenxr1-monado libopenxr-loader1
# openxr-layer-corevalidation vulkan-validationlayers mesa-vulkan-drivers.
# XR_PREFIX points at an unpacked copy of them instead of /usr.
# The log is kept in xr-desktop-MODE/ beside the current directory.
set -u
BIN=$1 MODE=${2:-poll4} PREFIX=${XR_PREFIX:-/usr}
OUT=$PWD/xr-desktop-$MODE
LIB=$PREFIX/lib/x86_64-linux-gnu
rm -rf "$OUT"
mkdir -p "$OUT/run" "$OUT/config" "$OUT/data"
chmod 700 "$OUT/run"

export XDG_RUNTIME_DIR="$OUT/run" XDG_CONFIG_HOME="$OUT/config"
export LD_LIBRARY_PATH="$LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export VK_LOADER_DRIVERS_SELECT='lvp*'

XRT_COMPOSITOR_NULL=1 P_OVERRIDE_ACTIVE_CONFIG=remote XRT_NO_STDIN=1 \
    "${MONADO_SERVICE:-$PREFIX/bin/monado-service}" > "$OUT/monado.log" 2>&1 < /dev/null &
SERVICE=$!
fail() {
    echo "FAILED: $*" | tee -a "$OUT/failures.log"
    FAIL=1
}

# The short modes share a runner and Monado's controller port. Leave
# time for log upload and the next mode even if shutdown wedges.
finish() {
    result=$?
    if kill "$SERVICE" 2>/dev/null; then
        ticks=0
        while [ "$ticks" -lt 50 ]; do
            kill -0 "$SERVICE" 2>/dev/null || break
            ticks=$((ticks + 1))
            sleep 0.1
        done
        if [ "$ticks" -eq 50 ] && kill -KILL "$SERVICE" 2>/dev/null; then
            fail "Monado ignored shutdown for 5s"
            result=1
        fi
    fi
    wait "$SERVICE" 2>/dev/null
    if [ "$result" -ne 0 ] && [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
        {
            echo "### XR session failed ($MODE)"
            echo
            for log in failures.log validation.log app.log monado.log; do
                [ -s "$OUT/$log" ] || continue
                echo "    --- $log ---"
                tail -c 4096 "$OUT/$log" | tail -n 16 | sed 's/^/    /'
                echo
            done
        } >> "$GITHUB_STEP_SUMMARY"
    fi
    exit "$result"
}
trap finish EXIT
i=0
while [ ! -S "$OUT/run/monado_comp_ipc" ]; do
    i=$((i + 1))
    if [ $i -gt 100 ] || ! kill -0 $SERVICE 2>/dev/null; then
        fail "monado-service did not start"; cat "$OUT/monado.log"; exit 1
    fi
    sleep 0.1
done

sed "s|\"library_path\": \"[^\"]*\"|\"library_path\": \"$LIB/libopenxr_monado.so\"|" \
    "$PREFIX/share/openxr/1/openxr_monado.json" > "$OUT/runtime.json"
mkdir "$OUT/layers"
sed "s|/usr/|$PREFIX/|" "$PREFIX"/share/openxr/1/api_layers/explicit.d/*.json > "$OUT/layers/core_validation.json"
# The polling run also covers a scaled eye buffer (a smaller one: no GPU here)
# and the smallest picture a slow GPU gets (quality.rs).
XR_LAYER=XR_APILAYER_LUNARG_core_validation
VK_LAYER=${XR_VK_LAYER-VK_LAYER_KHRONOS_validation}
SKIP= QUALITY= FAULT=
case $MODE in
    lost) INPUT= SCALE=50 ARG=lost LIMIT=60 FAULT=session-late ;;
    frame) INPUT= SCALE= ARG= LIMIT=110 ;;
    first) INPUT=poll4 SCALE=50 ARG=first LIMIT=540 ;;
    first-90hz) INPUT=poll4 SCALE=50 ARG=first-90hz LIMIT=540 SKIP=land,sky,glow XR_LAYER= VK_LAYER= ;;
    90hz) INPUT= SCALE=50 ARG=90hz LIMIT=110 SKIP=land,sky,glow XR_LAYER= VK_LAYER= ;;
    *) INPUT=$MODE SCALE=90 ARG= LIMIT=110 QUALITY=4 ;;
esac
timeout -k 5 $LIMIT env \
    "debug.pulsefire.input=$INPUT" \
    "debug.pulsefire.scale=$SCALE" \
    "debug.pulsefire.skip=$SKIP" \
    "debug.pulsefire.quality=$QUALITY" \
    "debug.pulsefire.fail=$FAULT" \
    XR_RUNTIME_JSON="$OUT/runtime.json" \
    XR_API_LAYER_PATH="$OUT/layers" \
    XR_ENABLE_API_LAYERS=$XR_LAYER \
    XR_CORE_VALIDATION_EXPORT_TYPE=text \
    XR_CORE_VALIDATION_FILE_NAME="$OUT/openxr-validation.txt" \
    VK_ADD_LAYER_PATH="$PREFIX/share/vulkan/explicit_layer.d" \
    VK_INSTANCE_LAYERS="$VK_LAYER" \
    VK_LOADER_DEBUG=layer \
    "$BIN" "$OUT/data" $ARG > "$OUT/app.log" 2>&1
STATUS=$?

grep -a 'pulsefire: \(run \|session state\|recentred\|fatal\|panic\)\|xr_desktop:' "$OUT/app.log"
FAIL=0
if [ $STATUS -ne 0 ]; then
    if [ "$STATUS" -eq 124 ]; then
        fail "XR app timed out after ${LIMIT}s"
    else
        fail "XR app exit status $STATUS"
    fi
fi
if [ -n "$XR_LAYER" ]; then
    # A missing layer produces no VUIDs either. Require the whole session.
    for marker in VUID-CoreValidation-Initialize VUID-CoreValidation-Destroy; do
        if ! grep -aFq "$marker" "$OUT/openxr-validation.txt"; then
            fail "no $marker in OpenXR validation log"
        fi
    done
    # The Vulkan loader names the layers of each instance it makes. Run with
    # XR_VK_LAYER= to see this check fail.
    if ! grep -aq 'Insert instance layer "VK_LAYER_KHRONOS_validation"' "$OUT/app.log"; then
        fail "the Vulkan validation layer was not loaded"
    fi
fi
if [ -n "$QUALITY" ] && ! grep -aq "perf .*| quality $QUALITY" "$OUT/app.log"; then
    fail "the perf lines do not show quality $QUALITY"
fi
if [ -n "$FAULT" ]; then
    grep -aq "injected $FAULT failure" "$OUT/app.log" || fail "$FAULT never happened"
    grep -aq "run pause" "$OUT/app.log" || fail "the run was not paused and saved"
fi
if [ "$INPUT" = poll4 ]; then
    if ! grep -aFq 'input: polling every 4 ms' "$OUT/app.log" ||
        grep -aFq 'input poll stopped:' "$OUT/app.log"; then
        fail "4 ms polling unavailable or stopped"
    fi
fi
for f in "$OUT/app.log" "$OUT/openxr-validation.txt"; do
    [ -f "$f" ] || continue
    messages=$(grep -a 'VUID-\|VALID_ERROR\|VALID_WARNING\|Validation Error' "$f" |
        grep -v VALID_DEBUG | sort | uniq -c | sort -rn | head -20)
    if [ -n "$messages" ]; then
        printf '%s\n' "$messages" | tee -a "$OUT/validation.log"
        fail "validation messages in $f"
    fi
done
exit $FAIL
