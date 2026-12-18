#!/bin/sh
# Builds monado-service from Debian's own source of the installed version,
# with its null compositor at 90 Hz instead of 20 (a constant upstream).
# Debian's client library keeps working with it.
#
#   tools/monado_90hz.sh OUTPUT_BINARY        (as root, on Debian trixie)
set -eu
OUT=$1
VERSION=$(dpkg-query -W -f '${Version}' monado-service)
WORK=$(mktemp -d)
echo 'deb-src http://deb.debian.org/debian trixie main' > /etc/apt/sources.list.d/monado-src.list
apt-get update -q
apt-get install -y -q --no-install-recommends dpkg-dev cmake ninja-build pkg-config glslang-tools \
    libbsd-dev libcjson-dev libeigen3-dev libgl-dev libglvnd-dev libegl-dev libx11-dev libsystemd-dev libudev-dev libvulkan-dev
cd "$WORK"
apt-get source -q "monado=$VERSION"
cd monado-*/
NULL=src/xrt/compositor/null/null_compositor.c
grep -Fq 'frame_interval_ns = U_TIME_1S_IN_NS / 20;' $NULL
sed -i 's|frame_interval_ns = U_TIME_1S_IN_NS / 20;|frame_interval_ns = U_TIME_1S_IN_NS / 90;|' $NULL
cmake -G Ninja -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo -DGIT_DESC="$VERSION" \
    -DXRT_HAVE_SYSTEM_CJSON=ON -DXRT_FEATURE_STEAMVR_PLUGIN=OFF -DXRT_FEATURE_LIBMONADO=OFF \
    -DXRT_VULKAN_ENABLE_VALIDATION=OFF -DBUILD_DOC=OFF -DBUILD_TESTING=OFF
ninja -C build monado-service
mkdir -p "$(dirname "$OUT")"
cp "$(find build -type f -name monado-service)" "$OUT"
