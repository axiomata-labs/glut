#!/bin/sh
# Builds the plugin Glut's tests read documents with into ../reader.wasm. Needs rustup's toolchain with the target
# `wasm32-wasip2`, as ../plugin/build.sh says.
set -eu
cd "$(dirname "$0")"
RUSTUP="$(command -v rustup || echo /opt/homebrew/opt/rustup/bin/rustup)"
SYSROOT="$("$RUSTUP" run stable rustc --print sysroot)"
RUSTC="$SYSROOT/bin/rustc" "$SYSROOT/bin/cargo" build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/glut_test_reader.wasm ../reader.wasm
ls -l ../reader.wasm
