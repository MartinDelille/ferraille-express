#!/bin/sh
# Builds the web version in dist/. Passes its arguments to cargo build.
# Needs the wasm32-unknown-unknown target and wasm-bindgen-cli, in the same
# version as wasm-bindgen in Cargo.lock.
set -eu
cd "$(dirname "$0")/.."

cargo build --profile web --target wasm32-unknown-unknown "$@"
mkdir -p dist
wasm-bindgen --target web --no-typescript --remove-name-section --out-dir dist \
    target/wasm32-unknown-unknown/web/ferraille-express.wasm
cp web/index.html dist/
echo "Ready. Test with: python3 -m http.server --directory dist 8000"
