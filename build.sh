#!/bin/sh
set -eu
cd "$(dirname "$0")"
profile=${CLIENT_PROFILE:-release}
case "$profile" in
    release|performance) ;;
    *) echo "CLIENT_PROFILE must be release or performance" >&2; exit 2 ;;
esac
cargo build --locked --profile "$profile" --target wasm32-unknown-unknown -p voxel42-client
wasm-bindgen --target web --out-dir web/pkg --out-name voxel42 --no-typescript \
    target/wasm32-unknown-unknown/"$profile"/voxel42_client.wasm
