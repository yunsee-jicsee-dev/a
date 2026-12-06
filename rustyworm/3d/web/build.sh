#!/bin/sh
# The web version as one HTML file: dist/rustyworm3d.html.
# Run from the rustyworm folder: bash 3d/web/build.sh
set -e
cd "$(dirname "$0")/../.."
cargo build -p rustyworm3d-web --release --target wasm32-unknown-unknown
mkdir -p dist
python3 3d/web/inline.py 3d/web/shell.html target/wasm32-unknown-unknown/release/rustyworm3d_web.wasm dist/rustyworm3d.html
