#!/usr/bin/env bash
# What the shaders cost on the Quest 3's GPU, without one: Mesa's open driver
# for Adreno compiles them for that chip (Adreno 740v3) over a stand-in
# kernel, and prints its machine code and the size of it. Nothing is drawn.
# The headset's own compiler is Qualcomm's, so the figures rank shaders and
# show what a change does; they are not a time.
#
#   tools/try.sh 'tools/adreno_cost.sh'      builds Mesa's driver: a runner's job
#
# The machine code lands in out/adreno.txt.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
version=${MESA:-25.3.1}
work=${ADRENO_DIR:-$HOME/adreno}
mkdir -p "$work" out

mesa() {
    sudo apt-get update -q
    sudo apt-get install -y -q meson ninja-build python3-mako python3-yaml python3-packaging libdrm-dev glslang-tools glslc libvulkan1 \
        libvulkan-dev bison flex pkg-config zlib1g-dev libzstd-dev libexpat1-dev libarchive-dev libxml2-dev spirv-tools
    curl -fsSL "https://archive.mesa3d.org/mesa-$version.tar.xz" | tar -xJ -C "$work"
    cd "$work/mesa-$version"
    meson setup build -Dbuildtype=release -Dplatforms= -Dgallium-drivers= -Dvulkan-drivers=freedreno -Dfreedreno-kmds=msm \
        -Dtools=drm-shim -Dopengl=false -Dgles1=disabled -Dgles2=disabled -Dglx=disabled -Degl=disabled -Dgbm=disabled -Dllvm=disabled
    ninja -C build src/freedreno/vulkan/libvulkan_freedreno.so src/freedreno/drm-shim/libfreedreno_noop_drm_shim.so
}

(mesa) > "$work/mesa.log" 2>&1 &
mesa=$!
while ! command -v glslc > /dev/null && kill -0 $mesa 2> /dev/null; do sleep 2; done
build=0
cargo build -q --manifest-path crates/quest/Cargo.toml --features desktop --example shader_cost || build=$?
wait $mesa || { tail -60 "$work/mesa.log"; exit 1; }
[ $build = 0 ] || exit $build
b="$work/mesa-$version/build"
export LD_PRELOAD=$(find "$b" -name '*noop_drm_shim.so')
export VK_DRIVER_FILES=$work/icd.json
echo "{\"file_format_version\": \"1.0.0\", \"ICD\": {\"library_path\": \"$b/src/freedreno/vulkan/libvulkan_freedreno.so\", \"api_version\": \"1.3.0\"}}" > "$VK_DRIVER_FILES"
FD_CHIP_ID=${FD_CHIP_ID:-0x43050b00} IR3_SHADER_DEBUG=vs,fs MESA_SHADER_CACHE_DISABLE=1 \
    crates/quest/target/debug/examples/shader_cost > out/adreno.txt 2>&1 || { tail -40 out/adreno.txt; exit 1; }
python3 tools/adreno_paths.py out/adreno.txt
