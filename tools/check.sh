#!/usr/bin/env bash
# What breaks the build most often, before a push: Clippy as CI runs it, and a
# type check of the desktop binaries and the XR host, which CI
# builds and a plain `cargo test` does not. Runs no tests. About a minute.
#
# Needs no shader compiler: a stand-in writes empty shaders, into a target
# folder of its own so that no real build ever picks them up.
set -uo pipefail
cd "$(dirname "$0")/.."
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
lints=(-D warnings -A clippy::style -A clippy::complexity)

mkdir "$logs/bin"
cat > "$logs/bin/glslc" <<'EOF'
#!/usr/bin/env bash
# SPIR-V's magic number and an empty header, to the file after -o.
while [ $# -gt 0 ]; do
    if [ "$1" = -o ]; then printf '\x03\x02\x23\x07\0\0\1\0\0\0\0\0\1\0\0\0\0\0\0\0' > "$2"; fi
    shift
done
EOF
chmod +x "$logs/bin/glslc"

workspace() { cargo clippy --workspace --all-targets -- "${lints[@]}"; }
quest() { cargo clippy --manifest-path crates/quest/Cargo.toml --lib --tests -- "${lints[@]}"; }
binaries() {
    env -u ANDROID_NDK_HOME -u ANDROID_NDK_ROOT -u ANDROID_NDK PATH="$logs/bin:$PATH" \
        cargo check --manifest-path crates/quest/Cargo.toml --features xr-desktop,fault-injection --all-targets --target-dir crates/quest/target/check
}

failed=0
run() { "$1" > "$logs/$1" 2>&1 || { echo "FAIL $1"; grep -vE '^ *(Compiling|Checking|Blocking|Finished)' "$logs/$1" | tail -60; return 1; }; echo "ok   $1"; }
# The workspace beside Quest's two, which share most of their crates.
run workspace & first=$!
run quest || failed=1
run binaries || failed=1
wait "$first" || failed=1
exit $failed
