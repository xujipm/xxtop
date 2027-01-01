#!/bin/sh
# Build the native Apple Silicon binary without embedding local paths.
set -eu
cd "$(dirname "$0")/.."
test "$(uname -s)" = Darwin && test "$(uname -m)" = arm64 || {
    echo "Run this build on an Apple Silicon Mac" >&2
    exit 1
}
root=$(pwd -P)
out="$root/dist/macos"
mkdir -p "$out" "${CARGO_TARGET_DIR:-$root/target}"
CARGO_TARGET_DIR=$(cd "${CARGO_TARGET_DIR:-$root/target}" && pwd -P)
export CARGO_TARGET_DIR
cargo_dir=$(cd "${CARGO_HOME:-$HOME/.cargo}" && pwd -P)
sep=$(printf '\037')
flags=${CARGO_ENCODED_RUSTFLAGS-}
if [ -z "${CARGO_ENCODED_RUSTFLAGS+x}" ]; then
    set -f
    for flag in ${RUSTFLAGS-}; do
        flags="$flags${flags:+$sep}$flag"
    done
    set +f
fi
flags="$flags${flags:+$sep}--remap-path-prefix=$root=/src/xxtop"
flags="$flags$sep--remap-path-prefix=$CARGO_TARGET_DIR=/build"
flags="$flags$sep--remap-path-prefix=$cargo_dir=/cargo"
if [ -n "${RUSTUP_HOME-}" ]; then
    rustup_dir=$(cd "$RUSTUP_HOME" && pwd -P)
    flags="$flags$sep--remap-path-prefix=$rustup_dir=/rustup"
fi
export CARGO_ENCODED_RUSTFLAGS="$flags"
cargo build --locked --release --target aarch64-apple-darwin
install -m755 "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/xxtop" "$out/xxtop-macos-arm64"
cd "$out"
shasum -a 256 xxtop-macos-arm64 > SHA256SUMS
cat SHA256SUMS
