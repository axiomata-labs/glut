#!/bin/sh
# Builds the plugin Glut's tests draw with into ../drawer.wasm. Needs rustup's toolchain with the target
# `wasm32-wasip2`, as ../plugin/build.sh says.
set -eu
cd "$(dirname "$0")"
RUSTUP="$(command -v rustup || echo /opt/homebrew/opt/rustup/bin/rustup)"
SYSROOT="$("$RUSTUP" run stable rustc --print sysroot)"
RUSTC="$SYSROOT/bin/rustc" "$SYSROOT/bin/cargo" build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/glut_test_drawer.wasm ../drawer.wasm
ls -l ../drawer.wasm
