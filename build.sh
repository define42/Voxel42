#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked --release --target wasm32-unknown-unknown -p voxel42-client
wasm-bindgen --target web --out-dir web/pkg --out-name voxel42 --no-typescript \
    target/wasm32-unknown-unknown/release/voxel42_client.wasm
