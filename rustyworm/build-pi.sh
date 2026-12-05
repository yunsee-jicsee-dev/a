#!/bin/sh
# Build static Raspberry Pi binaries into dist/ (no cross gcc needed: Rust's
# own lld links against the musl targets' bundled C library).
#   dist/rustyworm-arm64  64-bit Raspberry Pi OS (Pi 3/4/5, Zero 2 W)
#   dist/rustyworm-armhf  32-bit Raspberry Pi OS (every Pi, Zero included)
set -e
cd "$(dirname "$0")"
rustup target add aarch64-unknown-linux-musl arm-unknown-linux-musleabihf
export RUSTFLAGS="-C linker=rust-lld -C linker-flavor=ld.lld -C target-feature=+crt-static"
cargo build --release --target aarch64-unknown-linux-musl
cargo build --release --target arm-unknown-linux-musleabihf
mkdir -p dist
cp target/aarch64-unknown-linux-musl/release/rustyworm dist/rustyworm-arm64
cp target/arm-unknown-linux-musleabihf/release/rustyworm dist/rustyworm-armhf
(cd dist && sha256sum rustyworm-arm64 rustyworm-armhf > SHA256SUMS)
ls -l dist
