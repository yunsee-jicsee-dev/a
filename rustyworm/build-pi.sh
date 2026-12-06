#!/bin/sh
# Build what goes in dist/ (no cross gcc needed: Rust's own lld links
# against the musl targets' bundled C library):
#   dist/rustyworm-arm64    terminal version, 64-bit Raspberry Pi OS (Pi 3/4/5, Zero 2 W)
#   dist/rustyworm-armhf    terminal version, 32-bit Raspberry Pi OS (every Pi, Zero included)
#   dist/rustyworm3d-arm64  3D version, 64-bit Raspberry Pi OS
#   dist/rustyworm3d-armhf  3D version, 32-bit Raspberry Pi OS (Pi 2 and newer, Zero 2 W)
#   dist/rustyworm3d.html   3D version for web browsers
#   dist/SHA256SUMS         checksums of all of them
set -e
cd "$(dirname "$0")"
rustup target add aarch64-unknown-linux-musl arm-unknown-linux-musleabihf armv7-unknown-linux-musleabihf wasm32-unknown-unknown
(
  export RUSTFLAGS="-C linker=rust-lld -C linker-flavor=ld.lld -C target-feature=+crt-static"
  cargo build --release -p rustyworm --target aarch64-unknown-linux-musl
  cargo build --release -p rustyworm --target arm-unknown-linux-musleabihf
  cargo build --release -p rustyworm3d --bin rustyworm3d --target aarch64-unknown-linux-musl
  cargo build --release -p rustyworm3d --bin rustyworm3d --target armv7-unknown-linux-musleabihf
)
mkdir -p dist
cp target/aarch64-unknown-linux-musl/release/rustyworm dist/rustyworm-arm64
cp target/arm-unknown-linux-musleabihf/release/rustyworm dist/rustyworm-armhf
cp target/aarch64-unknown-linux-musl/release/rustyworm3d dist/rustyworm3d-arm64
cp target/armv7-unknown-linux-musleabihf/release/rustyworm3d dist/rustyworm3d-armhf
sh 3d/web/build.sh
(cd dist && ls -1 | grep -vx SHA256SUMS | xargs sha256sum > SHA256SUMS)
ls -l dist
