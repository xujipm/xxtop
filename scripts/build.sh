#!/bin/sh
# Rust's musl targets link the prebuilt C runtime via rust-lld, including
# when compiling Linux binaries from an Apple Silicon build host.
set -eu
cd "$(dirname "$0")/.."
out=$PWD/dist
mkdir -p "$out"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
# Strip build-machine paths from file!() and panic locations in dependencies
# as well as xxtop. Cargo's encoded form also handles directories with spaces.
sep=$(printf '\037')
flags=${CARGO_ENCODED_RUSTFLAGS-}
if [ -z "${CARGO_ENCODED_RUSTFLAGS+x}" ]; then
    set -f
    for flag in ${RUSTFLAGS-}; do
        flags="$flags${flags:+$sep}$flag"
    done
    set +f
fi
cargo_dir=${CARGO_HOME:-"$HOME/.cargo"}
flags="$flags${flags:+$sep}--remap-path-prefix=$PWD=/src/xxtop"
flags="$flags$sep--remap-path-prefix=$CARGO_TARGET_DIR=/build"
export CARGO_ENCODED_RUSTFLAGS="$flags$sep--remap-path-prefix=$cargo_dir=/cargo"
cargo build --locked --release --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl
for pair in x86_64:amd64 aarch64:arm64; do
    rust_arch="${pair%:*}"
    arch="${pair#*:}"
    install -m755 "$CARGO_TARGET_DIR/$rust_arch-unknown-linux-musl/release/xxtop" "$out/xxtop-linux-$arch"
done
cd "$out"
if command -v sha256sum >/dev/null; then
    sha256sum xxtop-linux-amd64 xxtop-linux-arm64 >SHA256SUMS
else
    shasum -a 256 xxtop-linux-amd64 xxtop-linux-arm64 >SHA256SUMS
fi
cat SHA256SUMS
